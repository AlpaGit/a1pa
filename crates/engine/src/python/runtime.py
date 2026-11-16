"""Private persistent interpreter. Its wire never uses stdout or stderr."""
import ast
import itertools
import json
import os
import queue
import signal
import socket
import subprocess
import sys
import threading
import traceback


def serve(address, token):
    wire = socket.create_connection(("127.0.0.1", int(address)))
    stream = wire.makefile("r", encoding="utf-8")
    sending = threading.Lock()
    waiting = {}
    waiting_lock = threading.Lock()
    numbers = itertools.count(1)
    cells = queue.Queue()
    current = threading.local()
    jobs = {}
    jobs_lock = threading.RLock()
    jobs_changed_condition = threading.Condition(jobs_lock)

    class Output:
        """Bounded head and tail, before a huge print can consume the host's RAM."""
        def __init__(self):
            self.head = ""
            self.tail = ""
            self.bytes = 0

        def write(self, value):
            data = str(value).encode("utf-8", "replace")
            self.bytes += len(data)
            room = 15000 - len(self.head.encode("utf-8"))
            self.head += data[:max(0, room)].decode("utf-8", "ignore")
            self.tail = (self.tail.encode("utf-8") + data[max(0, room):])[-15000:].decode("utf-8", "ignore")
            return len(value)

        def flush(self):
            pass

        def text(self):
            gap = "\n(output clipped; head and tail shown)\n" if self.bytes > 30000 else ""
            return self.head + gap + self.tail

    class Router:
        def __init__(self, raw):
            self.raw = raw

        def write(self, value):
            target = getattr(current, "output", None)
            return (target if target is not None else self.raw).write(value)

        def flush(self):
            self.raw.flush()

    sys.stdout = Router(sys.stdout)
    sys.stderr = Router(sys.stderr)

    def send(value):
        data = (json.dumps(value, ensure_ascii=False) + "\n").encode("utf-8")
        with sending:
            wire.sendall(data)

    def rpc(name, **arguments):
        number = next(numbers)
        answer = queue.Queue(1)
        with waiting_lock:
            waiting[number] = answer
        send({"kind": "rpc", "id": number, "cell": getattr(current, "cell", 0),
              "name": name, "arguments": arguments})
        value = answer.get()
        if "error" in value:
            raise RuntimeError(value["error"])
        return value.get("value")

    if os.name != "nt":
        class Popen(subprocess.Popen):
            """Register a separate process group before user code can reap its leader."""
            def __init__(self, *args, **kwargs):
                super().__init__(*args, **kwargs)
                # A default child belongs to the kernel's guarded group. A new session or
                # group needs its own ownership, including when its shell exits immediately.
                if os.getpgid(self.pid) == self.pid:
                    rpc("guard_process", pid=self.pid)

        subprocess.Popen = Popen

    def zoom(id, n=1, at=0):
        """Open a memory line, or its whole message with n=1. Never search memory files."""
        return rpc("zoom", id=id, n=n, at=at)

    def date(id):
        """Date and time of a memory message."""
        return rpc("date", id=id)

    def ask(questions=None, next=None):
        """Ask structured user questions; returns now, later answers arrive as user messages.

        Each question: question, context, options [{label, detail, recommended}],
        multiple, blocks. Only blocks an irreversible or external action.
        """
        return rpc("ask", questions=questions or [], next=next)

    def goal(objective=None, status=None, reason=None):
        """Set an objective only if the user asked. complete needs evidence; paused only at
        the user's request; blocked only when progress requires the user. Existing judge applies.
        """
        return rpc("goal", objective=objective, status=status, reason=reason)

    def set_wake(name, every, instruction, runs=None, until=None):
        """Wake this chat later: every is 10m, 2h, 1d or a five-field cron. End your turn meanwhile."""
        return rpc("set_wake", name=name, every=every, instruction=instruction, runs=runs, until=until)

    def remove_wake(name):
        return rpc("remove_wake", name=name)

    def display_image(path):
        """Send a local image in this cell's result to the model, not just its path."""
        return rpc("display_image", path=os.path.abspath(path))

    class MCP:
        def tools(self, server=None, tool=None):
            """List configured servers, or the selected server's schemas on demand."""
            return rpc("mcp_tools", server=server, tool=tool)

        def call(self, server, tool, input=None):
            return rpc("mcp_call", server=server, tool=tool, input=input or {})

    def job_snapshot():
        with jobs_lock:
            snapshot = []
            for number, job in jobs.items():
                running = job["stopping"] or job["process"].poll() is None
                if running:
                    snapshot.append({"id": str(number), "title": job["title"], "since": job["since"]})
                else:
                    job["done"] = True
            return snapshot

    def jobs_changed():
        # Build and send snapshots in the same order as their state changes.
        with jobs_lock:
            send({"kind": "jobs", "jobs": job_snapshot()})

    def background(command, cwd=None, shell=False):
        """Run a command in the background. Prefer an argv list; shell=True opts into the shell.
        Returns its id. Output is drained continuously, visible in a1pa, and its end wakes this chat.
        """
        import time
        number = next(numbers)
        process = subprocess.Popen(command, cwd=cwd, shell=shell, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                   creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                                   start_new_session=(os.name != "nt"))
        title = command if isinstance(command, str) else " ".join(map(str, command))
        job = {"process": process, "title": title, "since": int(time.time() * 1000), "output": "", "stopping": False, "done": False}
        with jobs_lock:
            jobs[number] = job
        jobs_changed()

        def drain():
            decoder = __import__("codecs").getincrementaldecoder("utf-8")("replace")
            while True:
                data = process.stdout.read1(4096)
                text = decoder.decode(data, final=not data)
                with jobs_lock:
                    # Keep live output bounded; the final report carries this same retained tail.
                    job["output"] = (job["output"] + text)[-65536:]
                if not data:
                    break
            # Poll and stopping share the lock. A finished child's PID is never handed to
            # the host after another thread has reaped it and the OS could reuse it.
            while True:
                with jobs_lock:
                    while job["stopping"]:
                        jobs_changed_condition.wait()
                    code = process.poll()
                    if code is not None:
                        job["done"] = True
                if code is not None:
                    break
                time.sleep(0.02)
            jobs_changed()
            send({"kind": "job_end", "id": str(number), "title": title,
                  "code": code, "output": job["output"]})
            # Finished output stays readable in Python until explicitly released.

        threading.Thread(target=drain, daemon=True).start()
        return str(number)

    def job_output(id, release=False):
        with jobs_lock:
            job = jobs.get(int(id))
            if job is None:
                raise KeyError(id)
            output = job["output"]
            if release and not job["stopping"] and job["process"].poll() is not None:
                del jobs[int(id)]
            return output

    def stop_job(id):
        with jobs_lock:
            job = jobs.get(int(id))
            if job is None:
                raise KeyError(id)
            while job["stopping"]:
                jobs_changed_condition.wait()
            if job["process"].poll() is not None:
                job["done"] = True
                return "This job has already ended."
            pid = job["process"].pid
            job["stopping"] = True
        try:
            # The reader can still answer job_output while this RPC waits for its reply.
            return rpc("stop_process", pid=pid)
        finally:
            with jobs_lock:
                job["stopping"] = False
                jobs_changed_condition.notify_all()

    namespace = {"__name__": "__main__", "zoom": zoom, "date": date, "ask": ask,
                 "goal": goal, "set_wake": set_wake, "remove_wake": remove_wake,
                 "display_image": display_image, "mcp": MCP(), "background": background,
                 "job_output": job_output, "stop_job": stop_job}

    def read_wire():
        try:
            for line in stream:
                value = json.loads(line)
                if value["kind"] == "exec":
                    cells.put(value)
                elif value["kind"] == "reply":
                    with waiting_lock:
                        answer = waiting.pop(value["id"], None)
                    if answer is not None:
                        answer.put(value)
                elif value["kind"] == "job_output":
                    try:
                        send({"kind": "done", "id": value["id"],
                              "text": job_output(value["job"])})
                    except Exception as error:
                        send({"kind": "done", "id": value["id"], "text": str(error)})
                elif value["kind"] == "job_stop":
                    threading.Thread(target=stop_job, args=(value["job"],), daemon=True).start()
        finally:
            # Parent closed the protocol: no interpreter or its commands survive it.
            if os.name != "nt":
                with jobs_lock:
                    for job in jobs.values():
                        if not job["done"]:
                            try:
                                os.killpg(job["process"].pid, signal.SIGKILL)
                            except ProcessLookupError:
                                pass
            os._exit(0)

    send({"kind": "hello", "token": token})
    # Bootstrap's standard-library modules are already loaded under -I. Project imports are
    # available to user cells afterwards, without letting socket.py replace the wire bootstrap.
    sys.path.insert(0, os.getcwd())
    threading.Thread(target=read_wire, daemon=True).start()
    while True:
        cell = cells.get()
        current.cell = cell["id"]
        output = Output()
        current.output = output
        # Python print is captured per cell; native descriptor writes are drained separately
        # by the host, never parsed as control and never labelled as another cell's result.
        try:
            tree = ast.parse(cell["code"], filename="<a1pa-python>", mode="exec")
            last = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
            exec(compile(tree, "<a1pa-python>", "exec"), namespace)
            if last is not None:
                value = eval(compile(ast.Expression(last.value), "<a1pa-python>", "eval"), namespace)
                if value is not None:
                    print(repr(value))
        except BaseException:
            traceback.print_exc()
        send({"kind": "done", "id": cell["id"], "text": output.text()})
        current.cell = 0
        current.output = None


serve(sys.argv[1], sys.argv[2])
