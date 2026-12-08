//! Lightweight Java source scanning and JUnit 5 / Mockito test generation.
//!
//! This is deliberately a conservative scanner, not a Java compiler. It
//! strips comments, tracks brace depth, and recognises the common declaration
//! shapes found in ordinary service/controller classes. Anything it cannot
//! classify is skipped rather than guessed, so the generated skeleton is
//! predictable and reviewable.

/// A field or constructor parameter that looks like a collaborator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collaborator {
    pub type_name: String,
    pub name: String,
}

/// A method worth generating a test stub for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaMethod {
    pub name: String,
    pub return_type: String,
    pub params: Vec<Collaborator>,
}

/// The parts of a Java class the generator needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaClass {
    pub package: String,
    pub name: String,
    pub collaborators: Vec<Collaborator>,
    pub methods: Vec<JavaMethod>,
}

const PRIMITIVES: &[&str] = &[
    "boolean", "byte", "short", "int", "long", "char", "float", "double", "void",
];

/// JDK / container types that should not become Mockito mocks.
fn is_plain_type(type_name: &str) -> bool {
    let base = type_name
        .split('<')
        .next()
        .unwrap_or(type_name)
        .trim()
        .rsplit('.')
        .next()
        .unwrap_or(type_name);
    if PRIMITIVES.contains(&base) {
        return true;
    }
    matches!(
        base,
        "String"
            | "Integer"
            | "Long"
            | "Short"
            | "Byte"
            | "Character"
            | "Boolean"
            | "Float"
            | "Double"
            | "Number"
            | "Object"
            | "BigDecimal"
            | "BigInteger"
            | "Date"
            | "LocalDate"
            | "LocalTime"
            | "LocalDateTime"
            | "Instant"
            | "Duration"
            | "UUID"
            | "Optional"
            | "List"
            | "ArrayList"
            | "Set"
            | "HashSet"
            | "Map"
            | "HashMap"
            | "Collection"
            | "Iterable"
            | "Stream"
            | "Class"
            | "Enum"
    )
}

/// Remove `//` and `/* */` comments while preserving string and char literals.
pub fn strip_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut in_string = false;
    let mut in_char = false;
    let mut escape = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '\'' {
            in_char = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn is_java_identifier(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// Extract a type name from a declaration prefix.
///
/// Handles generics (`Map<String,Integer>`), arrays (`User[]`), qualified
/// names (`java.util.List`) and leading modifiers (`private final X`).
fn type_from_decl(decl: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(decl.len());
    let mut depth = 0i32;
    for c in decl.chars() {
        if c == '<' {
            depth += 1;
            continue;
        }
        if c == '>' {
            depth -= 1;
            continue;
        }
        if depth == 0 {
            cleaned.push(c);
        }
    }
    const MODIFIERS: &[&str] = &[
        "private",
        "protected",
        "public",
        "final",
        "static",
        "transient",
        "volatile",
        "var",
    ];
    for token in cleaned
        .split(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '.' | ',' | '(' | ')'))
        .rev()
    {
        if !MODIFIERS.contains(&token) && is_java_identifier(token) {
            return Some(token.to_owned());
        }
    }
    None
}

/// Parse `Type name` pairs out of a parameter list.
fn parse_params(params: &str) -> Vec<Collaborator> {
    let mut result = Vec::new();
    for raw in split_top_level(params, ',') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        // Skip variadic and annotation-heavy tokens conservatively.
        let tokens: Vec<&str> = part.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        let name = tokens[tokens.len() - 1]
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$');
        if !is_java_identifier(name) {
            continue;
        }
        let type_decl = &part[..part.len() - name.len()];
        let Some(type_name) = type_from_decl(type_decl) else {
            continue;
        };
        result.push(Collaborator {
            type_name,
            name: name.to_owned(),
        });
    }
    result
}

/// Split on a delimiter that is not nested inside (), <> or {}.
pub fn split_top_level(input: &str, delimiter: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut paren = 0i32;
    let mut angle = 0i32;
    let mut brace = 0i32;
    for (idx, c) in input.char_indices() {
        match c {
            '(' => paren += 1,
            ')' => paren -= 1,
            '<' => angle += 1,
            '>' => angle -= 1,
            '{' => brace += 1,
            '}' => brace -= 1,
            _ => {}
        }
        if c == delimiter && paren == 0 && angle == 0 && brace == 0 {
            parts.push(input[start..idx].to_owned());
            start = idx + c.len_utf8();
        }
    }
    parts.push(input[start..].to_owned());
    parts
}

fn strip_annotations(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    let mut keep = true;
    for c in line.chars() {
        match c {
            '@' if depth == 0 => keep = false,
            '(' if !keep => depth += 1,
            ')' if !keep => {
                depth -= 1;
                if depth < 0 {
                    keep = true;
                }
            }
            ' ' | '\t' if !keep && depth == 0 => keep = true,
            _ => {}
        }
        if keep {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

/// Extract the package name.
pub fn parse_package(source: &str) -> Option<String> {
    let clean = strip_comments(source);
    for line in clean.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("package ") {
            let name = rest.trim().trim_end_matches(';').trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

/// Extract the top-level type name after `class`/`interface`/`enum`/`record`.
pub fn parse_class_name(source: &str) -> Option<String> {
    let clean = strip_comments(source);
    for token in ["class", "interface", "enum", "record"] {
        let needle = format!("{token} ");
        for (idx, _) in clean.match_indices(&needle) {
            let rest = &clean[idx + needle.len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if is_java_identifier(&name) {
                return Some(name);
            }
        }
    }
    None
}

/// Join lines in a class body into logical declarations. A declaration ends
/// at `;` or at the `{` that opens a method/constructor body.
fn logical_declarations(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    let mut decls = Vec::new();
    let mut buf = String::new();
    let mut paren = 0i32;
    let mut angle = 0i32;
    let mut brace = 0i32;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '(' => paren += 1,
            ')' => paren -= 1,
            '<' => angle += 1,
            '>' => angle -= 1,
            '{' => brace += 1,
            '}' => brace -= 1,
            _ => {}
        }
        buf.push(c);
        if (c == ';' && paren == 0 && angle == 0 && brace == 0)
            || (c == '{' && paren == 0 && angle == 0 && brace == 1)
        {
            let trimmed = buf.trim();
            if !trimmed.is_empty() && trimmed != ";" && trimmed != "{" {
                decls.push(trimmed.to_owned());
            }
            buf.clear();
            if c == '{' {
                // Skip the balanced method body. The `{` we just consumed
                // raised `brace` to 1; the whole body is balanced, so reset it
                // before scanning the next declaration.
                let mut depth = 1i32;
                i += 1;
                while i < chars.len() && depth > 0 {
                    match chars[i] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                brace = 0;
                paren = 0;
                angle = 0;
                continue;
            }
        }
        i += 1;
    }
    decls
}

/// Extract the text inside the class body.
fn class_body(source: &str) -> Option<String> {
    let clean = strip_comments(source);
    let mut indices: Vec<usize> = Vec::new();
    for token in ["class", "interface", "enum", "record"] {
        let needle = format!("{token} ");
        for (idx, _) in clean.match_indices(&needle) {
            indices.push(idx + needle.len());
        }
    }
    indices.sort_unstable();
    for start in indices {
        if let Some(open) = clean[start..].find('{') {
            let open = start + open;
            if let Some(close) = matching_brace(&clean, open) {
                return Some(clean[open + 1..close].to_owned());
            }
        }
    }
    None
}

fn matching_brace(source: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut in_char = false;
    let mut escape = false;
    for (idx, c) in source.char_indices().skip_while(|(i, _)| *i < open) {
        if in_string {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if in_char {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '\'' {
                in_char = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '\'' => in_char = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse the main parts of a Java class from its source text.
pub fn parse_class(source: &str) -> Option<JavaClass> {
    let name = parse_class_name(source)?;
    let package = parse_package(source).unwrap_or_default();
    let body = class_body(source)?;
    let mut collaborators: Vec<Collaborator> = Vec::new();
    let body = body.as_str();
    let mut methods: Vec<JavaMethod> = Vec::new();
    let mut constructor_params: Vec<Collaborator> = Vec::new();

    for raw in logical_declarations(body) {
        let line = strip_annotations(&raw.replace('\n', " "));
        let line = line
            .trim()
            .trim_end_matches('{')
            .trim_end_matches(';')
            .trim();
        if line.is_empty() || line.starts_with("static ") {
            continue;
        }
        if let Some(paren) = line.find('(') {
            let before = line[..paren].trim();
            let close = line.rfind(')').unwrap_or(line.len());
            let params = parse_params(&line[paren + 1..close]);
            if before == name {
                // Constructor: its parameters are the most reliable collaborators.
                if constructor_params.is_empty() {
                    constructor_params = params
                        .into_iter()
                        .filter(|p| !is_plain_type(&p.type_name))
                        .collect();
                }
                continue;
            }
            let tokens: Vec<&str> = before.split_whitespace().collect();
            if tokens.len() < 2 {
                continue;
            }
            let method_name = tokens[tokens.len() - 1];
            if !is_java_identifier(method_name) {
                continue;
            }
            let return_type = tokens[tokens.len() - 2]
                .split('<')
                .next()
                .unwrap_or(tokens[tokens.len() - 2])
                .to_owned();
            // Only public methods, or package-private ones without a modifier.
            let public = line.starts_with("public ")
                || !line.starts_with("private ") && !line.starts_with("protected ");
            if public {
                methods.push(JavaMethod {
                    name: method_name.to_owned(),
                    return_type,
                    params,
                });
            }
            continue;
        }
        // Field declaration ending in `;` — look for "Type name" without '='.
        if !line.contains('=') {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() >= 2 {
                let field_name = tokens[tokens.len() - 1];
                if is_java_identifier(field_name) {
                    let type_decl = &line[..line.len() - field_name.len()];
                    if let Some(type_name) = type_from_decl(type_decl)
                        && !is_plain_type(&type_name)
                        && !type_name.ends_with("Logger")
                    {
                        collaborators.push(Collaborator {
                            type_name,
                            name: field_name.to_owned(),
                        });
                    }
                }
            }
        }
    }

    if collaborators.is_empty() {
        collaborators = constructor_params;
    }
    // De-duplicate by type+name, keeping insertion order.
    let mut seen = std::collections::BTreeSet::new();
    collaborators.retain(|c| seen.insert(format!("{}|{}", c.type_name, c.name)));
    methods.retain(|m| m.name != name);
    Some(JavaClass {
        package,
        name,
        collaborators,
        methods,
    })
}

fn upper_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// A harmless placeholder value for a Given-clause sample declaration.
fn sample_value(java_type: &str) -> &'static str {
    match java_type {
        "byte" | "short" | "int" | "long" => "0",
        "float" => "0.0f",
        "double" => "0.0",
        "boolean" => "false",
        "char" => "'x'",
        _ => "null",
    }
}

/// Generate a JUnit 5 + Mockito test skeleton for a parsed class.
///
/// `@Test` methods are always parameterless: JUnit Jupiter has no
/// ParameterResolver for arbitrary production parameters, so a stub that
/// copies them into the signature fails before its body runs. Sample inputs
/// are instead emitted as commented declarations in the Given section.
/// Mockito imports and annotations are emitted together, only when the class
/// actually has collaborators to mock.
pub fn generate_test(class: &JavaClass) -> String {
    let test_class = format!("{}Test", class.name);
    let subject = lower_first(&class.name);
    let has_mocks = !class.collaborators.is_empty();
    let mut out = String::new();
    if !class.package.is_empty() {
        out.push_str(&format!("package {};\n\n", class.package));
    }
    out.push_str("import org.junit.jupiter.api.Test;\n");
    if has_mocks {
        out.push_str("import org.junit.jupiter.api.extension.ExtendWith;\n");
        out.push_str("import org.mockito.InjectMocks;\n");
        out.push_str("import org.mockito.Mock;\n");
        out.push_str("import org.mockito.junit.jupiter.MockitoExtension;\n");
    }
    out.push_str("\nimport static org.junit.jupiter.api.Assertions.*;\n");
    if has_mocks {
        out.push_str("import static org.mockito.Mockito.*;\n");
    }
    out.push('\n');
    if has_mocks {
        out.push_str("@ExtendWith(MockitoExtension.class)\n");
    }
    out.push_str(&format!("class {} {{\n\n", test_class));
    if has_mocks {
        for c in &class.collaborators {
            out.push_str(&format!(
                "    @Mock\n    private {} {};\n\n",
                c.type_name, c.name
            ));
        }
        out.push_str(&format!(
            "    @InjectMocks\n    private {} {};\n",
            class.name, subject
        ));
    }
    for method in &class.methods {
        out.push_str("\n    @Test\n");
        out.push_str(&format!(
            "    void should{}() {{\n",
            upper_first(&method.name)
        ));
        out.push_str("        // Given\n");
        for p in &method.params {
            out.push_str(&format!(
                "        // {} {} = {};\n",
                p.type_name,
                p.name,
                sample_value(&p.type_name)
            ));
        }
        out.push_str("\n        // When\n\n        // Then\n");
        if method.return_type != "void" {
            out.push_str("        // assertNotNull(result);\n");
        }
        out.push_str("    }\n");
    }
    if class.methods.is_empty() {
        if has_mocks {
            out.push_str(&format!(
                "\n    @Test\n    void contextLoads() {{\n        assertNotNull({subject});\n    }}\n"
            ));
        } else {
            out.push_str(
                "\n    @Test\n    void contextLoads() {\n        assertTrue(true);\n    }\n",
            );
        }
    }
    out.push_str("}\n");
    out
}

fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_line_and_block_comments_but_keeps_strings() {
        let src = "class A { // hi\n String url = \"http://x\"; /* block\n comment */ int n; }";
        let clean = strip_comments(src);
        assert!(clean.contains("http://x"));
        assert!(!clean.contains("block"));
        assert!(!clean.contains("hi"));
    }

    #[test]
    fn parses_package_and_class_name() {
        let src = "package com.example.demo;\npublic class UserService { }";
        assert_eq!(parse_package(src).as_deref(), Some("com.example.demo"));
        assert_eq!(parse_class_name(src).as_deref(), Some("UserService"));
    }

    #[test]
    fn parses_fields_methods_and_constructor_collaborators() {
        let src = r#"
package com.example;
public class UserService {
    private final UserRepository userRepository;
    private static final Logger log = LoggerFactory.getLogger(UserService.class);

    public UserService(UserRepository userRepository) {
        this.userRepository = userRepository;
    }

    public User findById(Long id) {
        return userRepository.findById(id).orElse(null);
    }

    public void deleteById(Long id) {
        userRepository.deleteById(id);
    }

    private String internal() { return "x"; }
}
"#;
        let class = parse_class(src).unwrap();
        assert_eq!(class.name, "UserService");
        assert_eq!(class.collaborators.len(), 1);
        assert_eq!(class.collaborators[0].type_name, "UserRepository");
        assert_eq!(class.methods.len(), 2);
        assert_eq!(class.methods[0].name, "findById");
        assert_eq!(class.methods[0].return_type, "User");
        assert_eq!(class.methods[0].params[0].name, "id");
    }

    #[test]
    fn generated_skeleton_contains_mock_and_test_stubs() {
        let src = r#"
package com.example;
public class UserService {
    private final UserRepository userRepository;
    public User findById(Long id) { return null; }
}
"#;
        let class = parse_class(src).unwrap();
        let out = generate_test(&class);
        assert!(out.contains("package com.example;"));
        assert!(out.contains("@ExtendWith(MockitoExtension.class)"));
        assert!(out.contains("@Mock"));
        assert!(out.contains("private UserRepository userRepository;"));
        assert!(out.contains("@InjectMocks"));
        assert!(out.contains("void shouldFindById("));
        assert!(out.contains("// Given"));
    }

    #[test]
    fn plain_types_are_not_mocked() {
        assert!(is_plain_type("String"));
        assert!(is_plain_type("java.util.List"));
        assert!(is_plain_type("List<User>"));
        assert!(is_plain_type("int"));
        assert!(!is_plain_type("UserRepository"));
    }

    #[test]
    fn splits_parameters_on_top_level_commas() {
        let parts = split_top_level("Map<String,Integer> map, List<String> items", ',');
        assert_eq!(parts.len(), 2);
        let params = parse_params("Map<String,Integer> map, List<String> items");
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name, "map");
        assert_eq!(params[0].type_name, "Map");
    }

    #[test]
    fn parameterized_method_generates_parameterless_test_with_given_samples() {
        let src = "package com.example;\npublic class MathUtil {\n    public int twice(int value) { return value * 2; }\n    public void now() { }\n}";
        let class = parse_class(src).unwrap();
        let out = generate_test(&class);
        // The exact defect from review: shouldTwice(int value) must not appear.
        assert!(out.contains("void shouldTwice()"), "{out}");
        assert!(
            !out.contains("void shouldTwice(") || out.contains("void shouldTwice()"),
            "{out}"
        );
        assert!(!out.contains("shouldTwice(int"), "{out}");
        assert!(!out.contains("shouldNow(int"), "{out}");
        assert!(out.contains("void shouldNow()"), "{out}");
        // Sample input goes into the Given section as a commented declaration.
        assert!(out.contains("// int value = 0;"), "{out}");
    }

    #[test]
    fn class_without_collaborators_has_no_mockito_imports_or_annotations() {
        let src = "package com.example;\npublic class MathUtil {\n    public int twice(int value) { return value * 2; }\n}";
        let class = parse_class(src).unwrap();
        assert!(class.collaborators.is_empty());
        let out = generate_test(&class);
        assert!(!out.contains("org.mockito"), "{out}");
        assert!(!out.contains("@InjectMocks"), "{out}");
        assert!(!out.contains("@ExtendWith"), "{out}");
        assert!(!out.contains("MockitoExtension"), "{out}");
    }

    #[test]
    fn context_loads_never_references_an_undeclared_subject_field() {
        // No collaborators and no methods: the fallback test must use an
        // always-available assertion, not the previous undeclared `sut` name.
        let plain = generate_test(&parse_class("package p;\npublic class Empty { }").unwrap());
        assert!(plain.contains("assertTrue(true);"), "{plain}");
        assert!(!plain.contains("sut"), "{plain}");

        // With collaborators but no methods: subject field exists, so it is
        // referenced by its real lower-camel name.
        let with_mock = generate_test(
            &parse_class("package p;\npublic class Service { private Repo repo; }").unwrap(),
        );
        assert!(with_mock.contains("assertNotNull(service);"), "{with_mock}");
        assert!(!with_mock.contains("assertNotNull(sut);"), "{with_mock}");
    }

    #[test]
    fn class_with_collaborators_pairs_mockito_imports_with_annotations() {
        let src = r#"
package com.example;
public class UserService {
    private final UserRepository userRepository;
    public User findById(Long id) { return null; }
}
"#;
        let class = parse_class(src).unwrap();
        let out = generate_test(&class);
        assert!(out.contains("import org.mockito.InjectMocks;"), "{out}");
        assert!(out.contains("import org.mockito.Mock;"), "{out}");
        assert!(
            out.contains("import org.mockito.junit.jupiter.MockitoExtension;"),
            "{out}"
        );
        assert!(out.contains("@InjectMocks"), "{out}");
        assert!(out.contains("@Mock"), "{out}");
        assert!(out.contains("@ExtendWith(MockitoExtension.class)"), "{out}");
    }
}
