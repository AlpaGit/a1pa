// The look remembered from the last visit (dark, light or the system's; the language; the
// signature color the PC gave), set before the first paint: an offline start never flashes the
// wrong theme.
(function () {
  try {
    var look = JSON.parse(localStorage.getItem("a1pa.look") || "null");
    if (look && look.theme) document.documentElement.setAttribute("data-theme", look.theme);
    var sig = look && look.sig;
    var color = /^(#[0-9a-f]{6}|transparent)$/;
    if (sig && sig.length === 2 && color.test(sig[0]) && color.test(sig[1])) {
      document.documentElement.style.setProperty("--sig-dark", sig[0]);
      document.documentElement.style.setProperty("--sig-light", sig[1]);
      document.documentElement.style.setProperty("--sig-dark-text", sig[0] === "transparent" ? "var(--text)" : sig[0]);
      document.documentElement.style.setProperty("--sig-light-text", sig[1] === "transparent" ? "var(--text)" : sig[1]);
    }
  } catch (e) {}
})();
