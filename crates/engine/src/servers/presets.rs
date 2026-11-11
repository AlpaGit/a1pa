//! Presets for servers of the user's own: where each service is, what it speaks, and what its
//! documentation says that its model list does not. Pure data, each read in the service's own
//! documentation on 2026-11-08 (the page is named above each); everything stays editable once a
//! server is added. A preset never decides anything on its own: what it fills is what the user
//! could type.

use crate::config::Protocol;

/// A service, as a preset fills its server's settings.
#[derive(Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// Up to and including its version: `{base}/chat/completions` and `{base}/models`.
    pub base_url: &'static str,
    pub protocol: Protocol,
    /// It runs on this machine: it takes no key, and the empty state offers it when it answers.
    pub local: bool,
    /// Asks for the usage at the end of a stream (`stream_options`): off where the service's
    /// requests take no field it lacks.
    pub usage_option: bool,
    /// The context its models hold when nothing else says (a server whose runtime window is
    /// smaller than its models' own).
    pub context: Option<u64>,
    /// Models its documentation describes, for what its list leaves out.
    pub models: &'static [PresetModel],
    /// Where a key is checked under its address, when its model list answers without one
    /// (docs/CONNECTORS.md §1.6). None: the model list.
    pub key_path: Option<&'static str>,
}

/// A model as a service's documentation describes it.
#[derive(Debug, PartialEq)]
pub struct PresetModel {
    pub id: &'static str,
    pub context: Option<u64>,
    pub max_output: Option<u64>,
    pub vision: Option<bool>,
    pub tools: Option<bool>,
    pub reasoning: Option<bool>,
    /// The efforts it takes, least first, as the service names them.
    pub efforts: &'static [&'static str],
}

/// A preset by id.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

const fn hosted(id: &'static str, name: &'static str, base_url: &'static str) -> Preset {
    Preset {
        id,
        name,
        base_url,
        protocol: Protocol::Chat,
        local: false,
        usage_option: true,
        context: None,
        models: &[],
        key_path: None,
    }
}

const fn local(id: &'static str, name: &'static str, base_url: &'static str) -> Preset {
    Preset {
        local: true,
        ..hosted(id, name, base_url)
    }
}

/// abliteration.ai's models (docs.abliteration.ai/models, 2026-11-08): all four reason and call
/// tools; the efforts are those its thinking page lists per model ("off" is `none`).
const ABLITERATION: &[PresetModel] = &[
    PresetModel {
        id: "abliterated-model-large-flash",
        context: Some(1_048_576),
        max_output: Some(262_144),
        vision: Some(true),
        tools: Some(true),
        reasoning: Some(true),
        efforts: &["none", "low", "high", "max"],
    },
    PresetModel {
        id: "abliterated-model",
        context: Some(262_144),
        max_output: Some(262_134),
        vision: Some(true),
        tools: Some(true),
        reasoning: Some(true),
        efforts: &[],
    },
    PresetModel {
        id: "abliterated-model-large-v2",
        context: Some(1_000_000),
        max_output: Some(999_990),
        vision: Some(false),
        tools: Some(true),
        reasoning: Some(true),
        efforts: &["low", "high", "max"],
    },
    PresetModel {
        id: "abliterated-model-large",
        context: Some(1_000_000),
        max_output: Some(999_990),
        vision: Some(false),
        tools: Some(true),
        reasoning: Some(true),
        efforts: &["none", "high", "max"],
    },
];

/// Hosted first, abliteration.ai at their head; then the servers that run on the machine.
pub const PRESETS: &[Preset] = &[
    Preset {
        models: ABLITERATION,
        // Read in https://docs.abliteration.ai/api/openai-compatibility
        ..hosted(
            "abliteration",
            "abliteration.ai",
            "https://api.abliteration.ai/v1",
        )
    },
    // Read in https://openrouter.ai/docs/api/reference/overview; its model list answers
    // without a key, its key's own page (`GET /key`, docs/api-reference/limits) only with one.
    Preset {
        key_path: Some("/key"),
        ..hosted("openrouter", "OpenRouter", "https://openrouter.ai/api/v1")
    },
    // Read in https://console.groq.com/docs/openai
    hosted("groq", "Groq", "https://api.groq.com/openai/v1"),
    // Read in https://docs.together.ai/docs/openai-api-compatibility
    hosted("together", "Together AI", "https://api.together.ai/v1"),
    // Read in https://docs.fireworks.ai/tools-sdks/openai-compatibility
    hosted(
        "fireworks",
        "Fireworks AI",
        "https://api.fireworks.ai/inference/v1",
    ),
    // Read in https://api-docs.deepseek.com/
    hosted("deepseek", "DeepSeek", "https://api.deepseek.com"),
    // Its requests take no field the schema lacks, and it has no `stream_options`; the usage
    // comes on the last chunk anyway.
    Preset {
        usage_option: false,
        // Read in https://docs.mistral.ai/api/endpoint/chat
        ..hosted("mistral", "Mistral", "https://api.mistral.ai/v1")
    },
    // Read in https://docs.x.ai/developers/rest-api-reference/inference/chat-completions
    hosted("xai", "xAI", "https://api.x.ai/v1"),
    // Read in https://aistudio.google.com/docs/openai
    hosted(
        "google",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
    ),
    // `stream_options` is not in its schema; the usage comes in the stream anyway.
    Preset {
        usage_option: false,
        // Read in https://inference-docs.cerebras.ai/resources/openai
        ..hosted("cerebras", "Cerebras", "https://api.cerebras.ai/v1")
    },
    // Its runtime window is not its models' own, and a longer prompt is cut without a word: 4096
    // tokens below 24 GiB of graphics memory (32k up to 48, 256k beyond, its context-length
    // page), the floor taken so that a model gets a view that fits; one with more is set by hand.
    Preset {
        context: Some(4096),
        // Read in https://docs.ollama.com/api/openai-compatibility
        ..local("ollama", "Ollama", "http://localhost:11434/v1")
    },
    // Read in https://lmstudio.ai/docs/developer/openai-compat
    local("lmstudio", "LM Studio", "http://localhost:1234/v1"),
    // Read in https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
    local("llamacpp", "llama.cpp", "http://localhost:9931/v1"),
    // Read in https://docs.vllm.ai/en/latest/serving/online_serving/openai_compatible_server/
    local("vllm", "vLLM", "http://localhost:8000/v1"),
];
