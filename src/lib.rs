//! JUnit Generator for OpenIDEA.
//!
//! Reads the Java source in the focused editor, scans the class, and produces
//! a JUnit 5 + Mockito test skeleton. The generated text is shown in a web view
//! where it can be copied or written into the project's test tree. Source code
//! is never sent to any network service: generation is pure local computation.

mod java;

use openidea_plugin::host::{self, storage};
use openidea_plugin::views::{Body, View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, LogLevel, Plugin, register_plugin};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use java::{JavaClass, generate_test, parse_class};

const VIEW: &str = "junit-generator";
const DRAFT_KEY: &str = "draft.v1";
const PAGE: &str = include_str!("page.html");
const MAX_SOURCE_BYTES: usize = 512 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Draft {
    #[serde(default)]
    test_name: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    package: String,
    #[serde(default)]
    class_name: String,
}

fn operation_log(message: &str) {
    host::log(LogLevel::Info, &format!("junit-generator {message}"));
}

fn post(message: &Value) -> Result<(), Error> {
    host::post_view_message(VIEW, &message.to_string())
}

fn post_error(message: &str) {
    let _ = post(&json!({ "op": "error", "error": message }));
}

fn load_draft() -> Draft {
    let Some(raw) = storage::get(DRAFT_KEY).ok().flatten() else {
        return Draft::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_draft(draft: &Draft) -> Result<(), Error> {
    let raw = serde_json::to_string(draft).map_err(|e| Error::Failed(e.to_string()))?;
    storage::set(DRAFT_KEY, &raw)
}

fn post_state(draft: &Draft) -> Result<(), Error> {
    post(&json!({
        "op": "state",
        "testName": draft.test_name,
        "content": draft.content,
        "package": draft.package,
        "className": draft.class_name
    }))
}

/// Read the focused Java editor and build a test skeleton from its source.
fn generate_from_editor(ctx: &Invocation) -> Result<Draft, Error> {
    let editor = ctx
        .editor()
        .ok_or_else(|| Error::Invalid("请先打开一个 Java 文件 / Open a Java file first".into()))?;
    let language = editor.language();
    if !language.eq_ignore_ascii_case("java") {
        return Err(Error::Invalid(
            "当前文件不是 Java / The active file is not Java".into(),
        ));
    }
    let document = editor.document()?;
    let source = document.text;
    if source.trim().is_empty() {
        return Err(Error::Invalid("Java 文件为空 / Java file is empty".into()));
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Error::Failed(format!(
            "源码超过 {MAX_SOURCE_BYTES} 字节限制 / Source exceeds {MAX_SOURCE_BYTES} bytes"
        )));
    }
    let class: JavaClass = parse_class(&source).ok_or_else(|| {
        Error::Invalid("未能识别 Java 类声明 / No Java class declaration found".into())
    })?;
    let content = generate_test(&class);
    if content.len() > MAX_OUTPUT_BYTES {
        return Err(Error::Failed(
            "生成结果过大 / Generated test is too large".into(),
        ));
    }
    let draft = Draft {
        test_name: format!("{}Test.java", class.name),
        content,
        package: class.package,
        class_name: class.name,
    };
    save_draft(&draft)?;
    Ok(draft)
}

/// Build a project-relative path for saving the generated test:
/// `src/test/java/<package>/<file>`.
fn test_path(package: &str, file_name: &str) -> String {
    // Only keep the basename, then allow letters/digits/_/- plus a single dot
    // for the extension. This blocks `..` and any directory traversal.
    let basename = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let safe_file: String = basename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let safe_file = safe_file.trim_matches('.').to_owned();
    let safe_file = if safe_file.is_empty() {
        "Test.java".to_owned()
    } else {
        safe_file
    };
    let mut segments: Vec<String> = vec!["src".to_owned(), "test".to_owned(), "java".to_owned()];
    for part in package.split('.') {
        if !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            segments.push(part.to_owned());
        }
    }
    segments.push(safe_file);
    segments.join("/")
}

fn handle_message(text: &str, ctx: &Invocation) -> Result<(), Error> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| Error::Invalid("页面消息格式不正确 / Invalid view message".into()))?;
    let op = value.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "init" => {
            let draft = load_draft();
            post_state(&draft)
        }
        "generate" => {
            let draft = generate_from_editor(ctx)?;
            post(
                &json!({ "op": "generated", "testName": draft.test_name, "content": draft.content, "package": draft.package, "className": draft.class_name }),
            )
        }
        "save" => {
            let content = value.get("content").and_then(Value::as_str).unwrap_or("");
            if content.trim().is_empty() {
                return Err(Error::Invalid("没有可保存的内容 / Nothing to save".into()));
            }
            if content.len() > MAX_OUTPUT_BYTES {
                return Err(Error::Failed("内容过大 / Content is too large".into()));
            }
            let package = value.get("package").and_then(Value::as_str).unwrap_or("");
            let file_name = value
                .get("fileName")
                .and_then(Value::as_str)
                .unwrap_or("Test.java");
            let path = test_path(package, file_name);
            let project = ctx
                .project()
                .ok_or_else(|| Error::Invalid("没有打开的项目 / No project is open".into()))?;
            if project.exists(&path).unwrap_or(false) {
                return Err(Error::Invalid(format!(
                    "文件已存在，未覆盖 / File already exists, not overwritten: {path}"
                )));
            }
            project.write_file(&path, content)?;
            let mut draft = load_draft();
            draft.content = content.to_owned();
            draft.package = package.to_owned();
            draft.test_name = file_name.to_owned();
            save_draft(&draft)?;
            post(&json!({ "op": "saved", "path": path }))
        }
        "copy" => {
            let text = value.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                return Err(Error::Invalid("没有可复制的内容 / Nothing to copy".into()));
            }
            if text.len() > MAX_OUTPUT_BYTES {
                return Err(Error::Failed("内容过大 / Content is too large".into()));
            }
            host::copy_to_clipboard(text)?;
            post(&json!({ "op": "copied" }))
        }
        _ => Err(Error::Invalid(format!(
            "未知操作 / Unknown operation: {op}"
        ))),
    }
}

#[derive(Default)]
struct JunitGenerator;

impl Plugin for JunitGenerator {
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "open" => {
                host::reveal_view(VIEW)?;
                post_state(&load_draft())?;
                Ok(None)
            }
            "generate" => {
                let draft = generate_from_editor(ctx)?;
                host::reveal_view(VIEW)?;
                post(
                    &json!({ "op": "generated", "testName": draft.test_name, "content": draft.content, "package": draft.package, "className": draft.class_name }),
                )?;
                Ok(Some(draft.test_name))
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }
}

impl Views for JunitGenerator {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::new(Body::Html(PAGE.into())))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        if let ViewEvent::Message(text) = event {
            let op = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("op").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "invalid_json".into());
            operation_log(&format!("request op={op}"));
            if let Err(error) = handle_message(&text, ctx) {
                post_error(&error.to_string());
            }
        }
        Ok(())
    }
}

register_plugin!(JunitGenerator, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn java_sample() -> &'static str {
        r#"package com.example;
public class UserService {
    private final UserRepository userRepository;
    public UserService(UserRepository userRepository) { this.userRepository = userRepository; }
    public User findById(Long id) { return null; }
    public void deleteById(Long id) { }
}
"#
    }

    #[test]
    fn test_path_places_file_under_src_test_java() {
        assert_eq!(
            test_path("com.example", "UserServiceTest.java"),
            "src/test/java/com/example/UserServiceTest.java"
        );
    }

    #[test]
    fn test_path_sanitizes_file_name() {
        assert_eq!(test_path("", "../evil.java"), "src/test/java/evil.java");
    }

    #[test]
    fn generate_reads_focused_java_editor() {
        let host = MockHost::install().with_capabilities(&["editor.read", "storage"]);
        host.open_editor("/p/UserService.java", "java", java_sample(), &[]);
        let mut plugin = JunitGenerator;
        plugin
            .run_command("generate", &host.invocation(), None)
            .unwrap();
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        assert_eq!(reply["op"], "generated");
        assert!(
            reply["content"]
                .as_str()
                .unwrap()
                .contains("shouldFindById")
        );
        assert_eq!(reply["className"], "UserService");
        assert_eq!(load_draft().class_name, "UserService");
    }

    #[test]
    fn generate_command_emits_parameterless_tests_for_parameterized_methods() {
        let host = MockHost::install().with_capabilities(&["editor.read", "storage"]);
        let src = "package com.example;\npublic class MathUtil {\n    public int twice(int value) { return value * 2; }\n}";
        host.open_editor("/p/MathUtil.java", "java", src, &[]);
        let mut plugin = JunitGenerator;
        plugin
            .run_command("generate", &host.invocation(), None)
            .unwrap();
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        let content = reply["content"].as_str().unwrap();
        assert!(content.contains("void shouldTwice()"), "{content}");
        assert!(!content.contains("shouldTwice(int"), "{content}");
        assert!(content.contains("// int value = 0;"), "{content}");
        assert!(!content.contains("org.mockito"), "{content}");
    }

    #[test]
    fn generate_rejects_non_java_editor() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        host.open_editor("/p/notes.txt", "plaintext", java_sample(), &[]);
        let mut plugin = JunitGenerator;
        let err = plugin
            .run_command("generate", &host.invocation(), None)
            .unwrap_err();
        assert!(err.to_string().contains("not Java"));
        assert!(host.view_messages().is_empty());
    }

    #[test]
    fn generate_rejects_source_without_class() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        host.open_editor("/p/x.java", "java", "// nothing here", &[]);
        let mut plugin = JunitGenerator;
        assert!(
            plugin
                .run_command("generate", &host.invocation(), None)
                .is_err()
        );
    }

    #[test]
    fn copy_routes_through_host_clipboard() {
        let host = MockHost::install().with_capabilities(&["clipboard"]);
        let mut plugin = JunitGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(json!({"op":"copy","text":"class XTest {}"}).to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert_eq!(host.clipboard().as_deref(), Some("class XTest {}"));
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        assert_eq!(reply["op"], "copied");
    }

    #[test]
    fn copy_rejects_empty_without_touching_clipboard() {
        let host = MockHost::install().with_capabilities(&["clipboard"]);
        let mut plugin = JunitGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(json!({"op":"copy","text":""}).to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!(host.clipboard().is_none());
        let raw = host.view_messages().pop().unwrap().1;
        assert!(raw.contains("\"op\":\"error\""), "{raw}");
        assert!(raw.contains("Nothing to copy"), "{raw}");
    }

    #[test]
    fn save_writes_project_file_and_reports_path() {
        let host =
            MockHost::install().with_capabilities(&["project.read", "project.write", "storage"]);
        host.add_project("/proj");
        let mut plugin = JunitGenerator;
        plugin.handle(
            VIEW,
            ViewEvent::Message(json!({"op":"save","content":"class ATest {}","package":"com.example","fileName":"ATest.java"}).to_string()),
            &host.invocation(),
        ).unwrap();
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        assert_eq!(reply["op"], "saved");
        assert_eq!(reply["path"], "src/test/java/com/example/ATest.java");
    }
}
