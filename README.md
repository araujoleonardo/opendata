<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="opendata-kit-visual/opendata-logo-fundo-escuro.svg">
    <img src="opendata-kit-visual/opendata-logo-fundo-claro.svg" alt="OpenData" height="56">
  </picture>
</p>

<p align="center">
  An open-source desktop SQL IDE and database manager built with Rust, Tauri 2 and React.
</p>

<p align="center">
  English · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/araujoleonardo/opendata/releases"><b>Releases</b></a>
  &nbsp;·&nbsp;
  <a href="PRODUCT.md">Product</a>
  &nbsp;·&nbsp;
  <a href="DESIGN.md">Design</a>
  &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

OpenData is a desktop SQL workbench based on [OpenIDEA](https://github.com/l0ng-ai/openidea), focused on connecting to databases, exploring schemas, writing and running SQL, and editing table data.

## Features

- **Database Explorer & Catalog** — connect to local files and network servers, choose schemas to introspect, search objects, view DDL, inspect ER diagrams and navigate foreign keys.
- **SQL Editor & Consoles** — dialect-aware SQL editing, catalog completion, query consoles with per-console sessions, manual transactions (commit/rollback), cancellation, query history and Explain plans.
- **Data Editor & Grid** — virtualized table grid, pagination, on-demand preview for large cells, filtering, transactional editing with optimistic conflict checks, CSV/JSON editors, import and export.
- **Schema Comparison & Dump Tools** — structural comparison with SQL migration previews and database dump/restore dialogs.
- **Connections & Security** — TLS, SSH tunnels, proxy support and OS credential-store integration.
- **Git, Terminal & Agents** — built-in Git for SQL scripts and migrations, integrated terminal, and AI agents with native database MCP tools and external MCP server configuration.

## Supported Databases

- SQLite
- PostgreSQL (and PgBouncer)
- MySQL / MariaDB
- SQL Server
- Oracle
- ClickHouse
- Snowflake
- Custom JDBC drivers (including DuckDB via JDBC; requires Java 17+)

## Development

Requires Rust, Node 22.22.2+ and `pnpm` (or `mise install`).

```bash
pnpm install
pnpm tauri dev
```

See [AGENTS.md](AGENTS.md) and [CONTRIBUTING.md](CONTRIBUTING.md) for architecture, checks and contribution guidelines.

## Plugins

Plugins are sandboxed WebAssembly components that can add actions, completion, tool windows, custom editors, themes, icon themes and languages. Manage them in **Settings › Plugins**.

## License

[Apache 2.0](LICENSE). Based on OpenIDEA; see [NOTICE](NOTICE) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

<sub>Not affiliated with JetBrains. IntelliJ IDEA and DataGrip are trademarks of JetBrains s.r.o.</sub>
