# JUnit Generator for OpenIDEA

Turn the Java class in the active editor into a JUnit 5 + Mockito test skeleton without leaving the IDE. Generation is pure local computation — no source code is sent anywhere.

## Features

- **One-command generation**: run *Generate Test from Editor* or right-click a Java file in the editor
- **Class scanning**: detects the package, class name, collaborator fields, constructor dependencies and public methods
- **Test skeleton**: a `@Test` stub per public method with Given/When/Then sections, plus `@Mock` and `@InjectMocks` wiring
- **Copy or save**: copy the generated test to the clipboard, or write it into `src/test/java/<package>/`
- **No overwrites**: if the target test file already exists, the plugin reports an error instead of replacing it
- **Bilingual UI**: switch between English and Chinese in one window

## Usage

1. Open a Java class in the editor (for example `UserService.java`).
2. Right-click and choose **Generate JUnit Test**, or run the command from the Tools menu.
3. Review the generated skeleton in the tool window. Fill in the Given/When/Then sections.
4. Click **Copy** to copy it, or **Save to project** to create `src/test/java/<package>/<Class>Test.java`.

The generated code is a starting point: it uses JUnit 5 (`org.junit.jupiter`) and Mockito's `MockitoExtension`, and adds `@Mock` fields for types that look like collaborators (interfaces and non-JDK types). Review imports and assertions before committing.

## Permissions

Declared in `plugin.toml`:

- `storage` — remember the last generated test between IDE restarts
- `editor.read` — read the Java source in the focused editor
- `project.read` / `project.write` — check for and create the test file in the project
- `clipboard` — copy the generated test

No network permission is requested. Generation never contacts an external service.

## Build

```bash
openidea-plugin build .
openidea-plugin pack . --key <private-key> --publisher handlos23 \
  --out dist/handlos23.junit-generator-0.1.0.oiplugin
openidea-plugin check dist/handlos23.junit-generator-0.1.0.oiplugin
```

See [docs/PUBLISHING.md](docs/PUBLISHING.md) for the full release flow.

## License

MIT
