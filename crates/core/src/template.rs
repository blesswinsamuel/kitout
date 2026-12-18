//! Template rendering (minijinja). Templates see the merged `vars` at the top
//! level, plus `host`, `os`, `arch`, `home`, and a `secret(ref)` function.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};
use minijinja::{Environment, ErrorKind, UndefinedBehavior, Value};

use crate::config::Vars;
use crate::secrets::Secrets;

pub struct Rendered {
    pub text: String,
    /// True when the template called `secret()`; the output is then written
    /// with mode 0600.
    pub uses_secrets: bool,
}

pub struct TemplateContext<'a> {
    pub vars: &'a Vars,
    pub host: &'a str,
    pub home: &'a str,
}

pub fn render(
    name: &str,
    source: &str,
    ctx: &TemplateContext,
    secrets: Arc<Secrets>,
) -> Result<Rendered> {
    let used = Arc::new(AtomicBool::new(false));
    let mut env = Environment::new();
    env.set_keep_trailing_newline(true);
    env.set_trim_blocks(true);
    env.set_lstrip_blocks(true);
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    {
        let used = used.clone();
        env.add_function("secret", move |reference: String| {
            used.store(true, Ordering::Relaxed);
            secrets
                .resolve(&reference)
                .map_err(|e| minijinja::Error::new(ErrorKind::InvalidOperation, format!("{e:#}")))
        });
    }

    let mut root = serde_json::Map::new();
    for (k, v) in ctx.vars {
        root.insert(k.clone(), serde_json::to_value(v)?);
    }
    root.insert("host".into(), ctx.host.into());
    root.insert("home".into(), ctx.home.into());
    root.insert("os".into(), os().into());
    root.insert("arch".into(), std::env::consts::ARCH.into());

    env.add_template(name, source)
        .map_err(|e| anyhow!("template {name}: {e:#}"))?;
    let text = env
        .get_template(name)
        .and_then(|t| t.render(Value::from_serialize(&root)))
        .map_err(|e| anyhow!("template {name}: {e:#}"))?;
    Ok(Rendered {
        text,
        uses_secrets: used.load(Ordering::Relaxed),
    })
}

/// `darwin` or `linux`, matching common dotfile conventions.
pub fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ctx(vars: &Vars) -> TemplateContext<'_> {
        TemplateContext {
            vars,
            host: "laptop",
            home: "/home/u",
        }
    }

    #[test]
    fn renders_vars_builtins_and_keeps_newline() {
        let mut vars = Vars::new();
        vars.insert("email".into(), "a@b.c".into());
        let s = Arc::new(Secrets::new(PathBuf::from("/"), PathBuf::from("/")));
        let r = render("t", "{{ email }} {{ host }} {{ home }}\n", &ctx(&vars), s).unwrap();
        assert_eq!(r.text, "a@b.c laptop /home/u\n");
        assert!(!r.uses_secrets);
    }

    #[test]
    fn undefined_var_is_an_error() {
        let vars = Vars::new();
        let s = Arc::new(Secrets::new(PathBuf::from("/"), PathBuf::from("/")));
        assert!(render("t", "{{ nope }}", &ctx(&vars), s).is_err());
    }

    #[test]
    fn secret_marks_output() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("s.env"), "K=v\n").unwrap();
        let vars = Vars::new();
        let s = Arc::new(Secrets::new(dir.path().to_path_buf(), PathBuf::from("/")));
        let r = render("t", "{{ secret('dotenv://~/s.env#K') }}", &ctx(&vars), s).unwrap();
        assert_eq!(r.text, "v");
        assert!(r.uses_secrets);
    }
}
