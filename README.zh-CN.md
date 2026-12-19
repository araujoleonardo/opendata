<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="opendata-kit-visual/opendata-logo-fundo-escuro.svg">
    <img src="opendata-kit-visual/opendata-logo-fundo-claro.svg" alt="OpenData" height="56">
  </picture>
</p>

<p align="center">
  基于 Rust、Tauri 2 和 React 构建的开源桌面 SQL IDE 与数据库管理工具。
</p>

<p align="center">
  <a href="README.md">English</a> · 简体中文
</p>

<p align="center">
  <a href="https://github.com/araujoleonardo/opendata/releases"><b>版本发布</b></a>
  &nbsp;·&nbsp;
  <a href="PRODUCT.md">产品说明</a>
  &nbsp;·&nbsp;
  <a href="DESIGN.md">设计规范</a>
  &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">参与贡献</a>
</p>

OpenData 基于 [OpenIDEA](https://github.com/l0ng-ai/openidea) 专注于 SQL 开发与数据库管理：连接数据库、浏览模式结构、编写和执行 SQL 以及编辑表数据。

## 核心功能

- **数据库浏览器与目录** — 支持本地数据库文件与网络服务器连接、按需内省模式、对象搜索、DDL 查看、ER 图以及外键导航。
- **SQL 编辑器与控制台** — 支持多方言 SQL 编辑、基于目录的自动补全、独立控制台会话、手动事务（提交/回滚）、查询取消、历史记录与执行计划（Explain）。
- **数据编辑器与表格** — 虚拟化结果网格、分页加载、大字段按需预览、过滤、带冲突检测的事务性编辑、CSV/JSON 编辑器以及导入/导出。
- **结构对比与转储工具** — 支持表结构对比与迁移 SQL 预览，以及数据库转储与恢复工具。
- **连接与安全** — 支持 TLS、SSH 隧道、代理配置以及系统凭据库存储。
- **Git、终端与智能体** — 内置 Git 用于管理 SQL 脚本与迁移，集成终端，并支持带内置数据库 MCP 与外部 MCP 服务器的智能体工作流。

## 支持的数据库

- SQLite
- PostgreSQL（含 PgBouncer）
- MySQL / MariaDB
- SQL Server
- Oracle
- ClickHouse
- Snowflake
- 自定义 JDBC 驱动（含通过 JDBC 连接 DuckDB，需要 Java 17+）

## 本地开发

需要 Rust、Node 22.22.2+ 与 `pnpm`（也可使用 `mise install`）。

```bash
pnpm install
pnpm tauri dev
```

架构说明、校验命令与贡献流程请参见 [AGENTS.md](AGENTS.md) 与 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 插件

插件以沙箱化 WebAssembly 组件运行，可扩展命令、补全、工具窗口、自定义编辑器、主题、图标主题与语言。可在 **Settings › Plugins** 中管理。

## 许可证

[Apache 2.0](LICENSE)。基于 OpenIDEA 构建；详见 [NOTICE](NOTICE) 与 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)。

<sub>与 JetBrains 无关。IntelliJ IDEA 与 DataGrip 为 JetBrains s.r.o. 的商标。</sub>
