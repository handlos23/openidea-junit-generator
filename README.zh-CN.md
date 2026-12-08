# JUnit Generator for OpenIDEA

在 OpenIDEA 中把当前编辑器里的 Java 类一键转换为 JUnit 5 + Mockito 测试骨架。生成过程完全在本地完成，源码不会发送到任何外部服务。

## 功能

- **一键生成**：运行「Generate Test from Editor」，或在编辑器中右键 Java 文件
- **类扫描**：识别包名、类名、依赖字段、构造器注入依赖和 public 方法
- **测试骨架**：每个 public 方法生成一个带 Given/When/Then 注释的 `@Test`，并配置 `@Mock` / `@InjectMocks`
- **复制或保存**：复制到剪贴板，或写入项目的 `src/test/java/<包名>/`
- **不覆盖**：目标测试文件已存在时报错，不会替换
- **中英界面**：一个窗口内切换英文和中文

## 使用

1. 在编辑器中打开一个 Java 类（如 `UserService.java`）。
2. 右键选择「生成 JUnit 测试」，或从 Tools 菜单运行命令。
3. 在工具窗口中检查生成的骨架，补全 Given/When/Then 部分。
4. 点击「复制」，或「保存到项目」创建 `src/test/java/<包名>/<类名>Test.java`。

生成的代码是起点：使用 JUnit 5（`org.junit.jupiter`）和 Mockito 的 `MockitoExtension`，并为看起来像依赖的类型（接口、非 JDK 类型）生成 `@Mock` 字段。提交前请检查 import 和断言。

## 权限

在 `plugin.toml` 中声明：

- `storage` — 在 IDE 重启之间保留上次生成的测试
- `editor.read` — 读取当前编辑器的 Java 源码
- `project.read` / `project.write` — 检查并创建项目中的测试文件
- `clipboard` — 复制生成的测试

不申请任何网络权限，生成过程不访问外部服务。

## 构建

```bash
openidea-plugin build .
openidea-plugin pack . --key <私钥> --publisher handlos23 \
  --out dist/handlos23.junit-generator-0.1.0.oiplugin
openidea-plugin check dist/handlos23.junit-generator-0.1.0.oiplugin
```

完整发布流程见 [docs/PUBLISHING.md](docs/PUBLISHING.md)。

## 许可证

MIT
