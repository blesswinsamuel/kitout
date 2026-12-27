use super::*;

fn with_profile(body: &str) -> Result<Config> {
    Config::parse(&format!(
        "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles: {{ p: {{ {body} }} }}"
    ))
}

fn error(body: &str) -> String {
    format!("{:#}", with_profile(body).unwrap_err())
}

#[test]
fn dock_entries_need_exactly_one_of_path_or_type() {
    let both = error("macos: { dock: { entries: [{path: /a, type: spacer}] } }");
    assert!(both.contains("not both"), "{both}");
    let neither = error("macos: { dock: { entries: [{}] } }");
    assert!(neither.contains("needs a path or a type"), "{neither}");
}

#[test]
fn dock_spacers_options_and_sections_are_checked() {
    let spacer = error("macos: { dock: { entries: [{type: big-spacer}] } }");
    assert!(spacer.contains("unknown spacer"), "{spacer}");
    let option = error("macos: { dock: { entries: [{path: /a, options: {colour: red}}] } }");
    assert!(option.contains("unknown option"), "{option}");
    let section = error("macos: { dock: { entries: [{path: /a, section: left}] } }");
    assert!(section.contains("must be apps or others"), "{section}");
}

#[test]
fn mas_ids_must_be_numbers() {
    let err = error("packages: { brew: { mas: [\"jq\"] } }");
    assert!(err.contains("is not a number"), "{err}");
    assert!(with_profile("packages: { brew: { mas: [497799835, \"497799835\"] } }").is_ok());
}

#[test]
fn default_apps_keys_and_paths_are_checked() {
    let key = error("macos: { defaultApps: { public.html: /Applications/Zen.app } }");
    assert!(key.contains("uti:"), "{key}");
    let path = error("macos: { defaultApps: { \"uti:public.html\": Zen.app } }");
    assert!(path.contains("must be absolute"), "{path}");
    assert!(
        with_profile("macos: { defaultApps: { \"uti:public.html\": ~/Applications/Zen.app } }")
            .is_ok()
    );
}

#[test]
fn nix_host_names_may_not_be_empty() {
    let err = Config::parse(
        "version: 1\nhosts: { h: { profiles: [p], nix: { host: \"  \" } } }\nprofiles: { p: {} }",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("nix.host must not be empty"),
        "{err}"
    );
    assert!(
        Config::parse(
            "version: 1\nhosts: { h: { profiles: [p], nix: { host: mac } } }\nprofiles: { p: {} }"
        )
        .is_ok()
    );
}

#[test]
fn harness_model_slots_agents_and_fallbacks_are_validated() {
    let body = |harness: &str, fields: &str| {
        format!(
            "agents: {{ providers: {{ p: {{ api: anthropic, baseUrl: https://api.example.com }} }}, harnesses: {{ {harness}: {{ providers: {{ p: {{ {fields} }} }} }} }} }}"
        )
    };
    let ok = with_profile(&body(
        "claude-code",
        "model: deepseek-chat, slots: { opus: deepseek-reasoner, haiku: deepseek-chat }",
    ))
    .unwrap();
    let slots = &ok.profiles["p"].agents.harnesses["claude-code"].providers["p"].slots;
    assert_eq!(slots["opus"], "deepseek-reasoner");
    assert_eq!(slots["haiku"], "deepseek-chat");

    let unknown = error(&body("claude-code", "slots: { fast: deepseek-chat }"));
    assert!(unknown.contains("unknown model slot"), "{unknown}");
    let empty = error(&body("claude-code", "slots: { opus: \"  \" }"));
    assert!(
        empty.contains("slots.opus: model must not be empty"),
        "{empty}"
    );
    let other = error(&body("codex", "slots: { opus: deepseek-chat }"));
    assert!(
        other.contains("model slots are not supported for codex"),
        "{other}"
    );

    let opencode = with_profile(&body(
        "opencode",
        "model: m, slots: { small: sm }, agents: { plan: pm, build: bm }",
    ))
    .unwrap();
    let configured = &opencode.profiles["p"].agents.harnesses["opencode"].providers["p"];
    assert_eq!(configured.slots["small"], "sm");
    assert_eq!(configured.agents["plan"], "pm");
    let unknown = error(&body("opencode", "slots: { big: m }"));
    assert!(unknown.contains("unknown model slot"), "{unknown}");
    let empty_agent = error(&body("opencode", "agents: { plan: \"  \" }"));
    assert!(
        empty_agent.contains("agents.plan: model must not be empty"),
        "{empty_agent}"
    );
    let bad_agent = error(&body("opencode", "agents: { \"bad id\": m }"));
    assert!(bad_agent.contains("invalid agent id"), "{bad_agent}");
    let agents_other = error(&body("codex", "agents: { plan: m }"));
    assert!(
        agents_other.contains("per-agent models are not supported for codex"),
        "{agents_other}"
    );
    let fallbacks_other = error(&body("opencode", "model: m, fallbacks: [m2]"));
    assert!(
        fallbacks_other.contains("model fallbacks are not supported for opencode"),
        "{fallbacks_other}"
    );

    let claw = with_profile(&body(
        "openclaw",
        "model: m, agents: { plan: pm }, fallbacks: [m2, m3]",
    ))
    .unwrap();
    let configured = &claw.profiles["p"].agents.harnesses["openclaw"].providers["p"];
    assert_eq!(configured.agents["plan"], "pm");
    assert_eq!(configured.fallbacks, ["m2", "m3"]);
    let no_model = error(&body("openclaw", "fallbacks: [m2]"));
    assert!(
        no_model.contains("model must be set before fallbacks"),
        "{no_model}"
    );
    let empty_fallback = error(&body("openclaw", "model: m, fallbacks: [\"  \"]"));
    assert!(
        empty_fallback.contains("fallbacks[0]: model must not be empty"),
        "{empty_fallback}"
    );

    let non_default = error(
        "agents: { providers: { p: { api: anthropic, baseUrl: https://a.test }, q: { api: anthropic, baseUrl: https://b.test } }, harnesses: { openclaw: { providers: { p: { model: m, fallbacks: [m2] }, q: { model: n } }, default: q } } }",
    );
    assert!(
        non_default.contains("only the default provider can set fallbacks"),
        "{non_default}"
    );
    let duplicate_slot = error(
        "agents: { providers: { p: { api: anthropic, baseUrl: https://a.test }, q: { api: anthropic, baseUrl: https://b.test } }, harnesses: { opencode: { providers: { p: { slots: { small: a } }, q: { slots: { small: b } } } } } }",
    );
    assert!(
        duplicate_slot.contains("model slot \"small\" is set for both"),
        "{duplicate_slot}"
    );
}

#[test]
fn mcp_servers_are_validated() {
    let body = |server: &str| format!("agents: {{ mcp: {{ github: {server} }} }}");
    assert!(
        with_profile(&body(
            "{ command: npx, args: [\"-y\", \"@modelcontextprotocol/server-github\"], env: { TOKEN: \"dotenv://~/.env#TOKEN\" } }"
        ))
        .is_ok()
    );
    assert!(
        with_profile(&body(
            "{ url: https://mcp.example.com/mcp, headers: { Authorization: \"keychain://mcp/token\" } }"
        ))
        .is_ok()
    );
    assert!(
        with_profile(&body(
            "{ url: https://mcp.example.com/mcp, transport: sse }"
        ))
        .is_ok()
    );

    let both = error(&body("{ command: npx, url: https://x.test }"));
    assert!(both.contains("not both"), "{both}");
    let neither = error(&body("{}"));
    assert!(neither.contains("needs a command or a url"), "{neither}");
    let bad_url = error(&body("{ url: ftp://x.test }"));
    assert!(bad_url.contains("http(s) URL"), "{bad_url}");
    let bad_ref = error(&body(
        "{ command: npx, env: { TOKEN: \"dotenv://~/.env\" } }",
    ));
    assert!(bad_ref.contains("valid secret reference"), "{bad_ref}");
    let headers = error(&body("{ command: npx, headers: { Authorization: token } }"));
    assert!(headers.contains("headers require a url"), "{headers}");
    let env = error(&body("{ url: https://x.test, env: { TOKEN: token } }"));
    assert!(env.contains("env requires a command"), "{env}");
    let transport = error(&body("{ command: npx, transport: sse }"));
    assert!(
        transport.contains("transport requires a url"),
        "{transport}"
    );
    let args = error(&body("{ url: https://x.test, args: [\"-y\"] }"));
    assert!(args.contains("args require a command"), "{args}");
    let name = error("agents: { mcp: { \"bad name\": { command: npx } } }");
    assert!(name.contains("invalid server name"), "{name}");
    let empty = error(&body("{ command: npx, env: { TOKEN: \"  \" } }"));
    assert!(empty.contains("value must not be empty"), "{empty}");
}

#[test]
fn generated_mode_cannot_be_written_by_hand() {
    let err = error("files: { ~/.config/x: { source: x, mode: generated } }");
    assert!(err.contains("implied by packages.mise"), "{err}");
}
