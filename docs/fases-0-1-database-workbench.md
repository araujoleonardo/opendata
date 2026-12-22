# Database Workbench — fases 0 e 1

[Abrir o plano da refatoração](plano-refatoracao-opendata.md)

## Decisões de implementação

- A experiência **Database Workbench** é opt-in. Ative em **Welcome › Customize › Workbench** ou procure **Database Workbench** em **Find Action**. A preferência é local e reversível.
- O modo usa a pasta aberta como projeto, com o fluxo normal de confiança. No primeiro projeto, use **Open Folder** e escolha a pasta onde ficam os arquivos SQL e as configurações de fontes.
- Em um projeto sem layout salvo, o modo abre a janela **Database**. Layouts de projeto e layouts nomeados têm precedência. **Window › Tool Window Layouts › Restore Default Layout** aplica o padrão do modo ativo.
- A barra principal do modo oferece atalhos de fonte, console e arquivos SQL recentes. Uma barra já personalizada tem precedência. O editor vazio dá acesso a **New Data Source…**, **Data Source from File…**, **Query Console** e **Recent SQL Files**. Essa última ação usa o histórico de arquivos existente, incluindo consoles e associações de tipos configuradas pelo usuário. **Database Output** acompanha o editor SQL ativo e oferece o seletor de consoles quando necessário.
- A adoção do modo como padrão, a identidade de distribuição e a remoção de recursos do IDE são decisões posteriores. A janela e os atalhos do perfil padrão continuam disponíveis.

## Linha de base

- Revisão de referência `84bbc87c8`. Os drivers, formatos de fontes, consoles e contratos IPC são os da revisão de referência.
- Ambiente desta rodada: macOS 27.3, arm64, Mac16,12, 16 GiB de RAM. Execução desktop com Node 22.22.2. O benchmark de frontend usa o bundle de produção no Chromium sem limitação artificial de CPU.
- O comando `pnpm perf -- --only startup --runs 5` mediu o projeto de demonstração da suíte, no perfil padrão, com um aquecimento e cinco amostras por revisão. A comparação abaixo usa rodadas sequenciais, depois dos builds e testes concorrentes. O orçamento de startup passou.

| Métrica                    | Revisão de referência | Após a fase 1 |
| -------------------------- | --------------------: | ------------: |
| Workbench pronto, mediana  |                277 ms |        270 ms |
| Primeiro conteúdo, mediana |                280 ms |        276 ms |
| Heap de JavaScript         |              22,4 MiB |      22,4 MiB |
| Nós DOM                    |                 1.205 |         1.205 |
| JavaScript inicial, gzip   |               542 KiB |       542 KiB |

Esses números cobrem o frontend. A memória total do desktop, as partidas frias de um pacote instalado e o desempenho com catálogos remotos grandes exigem a medição da seção 6 do plano.

### Fixture SQLite

Execute a partir da raiz do repositório. A pasta temporária é o projeto a abrir no aplicativo.

```sh
fixture_dir=$(mktemp -d)
sqlite3 -bail "$fixture_dir/orders.db" < fixtures/database-workbench/seed.sql
printf '%s\n' 'SELECT * FROM order_totals ORDER BY customer_id;' > "$fixture_dir/totals.sql"
sqlite3 -readonly -header -column "$fixture_dir/orders.db" < "$fixture_dir/totals.sql"
```

A fixture tem 100.000 pedidos, uma chave estrangeira, uma view, um índice e uma célula de 131.072 caracteres. A consulta retorna 50.000 pedidos por cliente e totais de 7.500.150.000 e 7.500.000.000 centavos, respectivamente. A execução via SQLite 3.54.0 confirmou esses valores.

### Cobertura de conectores

A coluna de capacidade resume os fluxos relevantes para a primeira versão. As guias descrevem diferenças por driver e dependências. [Guia de bancos](en/guide/database.mdx) · [Integrações Rust](../crates/ide-db/tests/integration/main.rs)

| Conector existente | Capacidade de referência                                                                                  | Ambiente para reproduzir                                                                                        |
| ------------------ | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| SQLite             | Arquivo, catálogo, console, transações e edição de tabela elegível                                        | Fixture local, integração SQLite do repositório                                                                 |
| PostgreSQL         | Conexão de rede, catálogo, console, transações por console no driver nativo e edição de tabela elegível   | Servidor descartável com `OPENIDEA_TEST_POSTGRES`. PgBouncer tem configuração de teste própria.                 |
| MySQL/MariaDB      | Conexão de rede, catálogo, console, transações e edição de tabela elegível                                | Um servidor descartável de cada produto. Os testes MySQL usam `OPENIDEA_TEST_MYSQL`.                            |
| SQL Server         | Catálogo, consulta e edição elegível. Leitura apenas bloqueia a edição na grade.                          | Servidor descartável com `OPENIDEA_TEST_SQLSERVER`.                                                             |
| Oracle             | Driver nativo thin, catálogo e console para versões suportadas                                            | Ambiente descartável com `OPENIDEA_ORACLE_TEST`.                                                                |
| ClickHouse         | Consulta via HTTP, catálogo e sessão nomeada. Escrita pela grade e transação manual indisponíveis.        | Fixture HTTP ou conta de teste com `CLICKHOUSE_TEST_HOST`, `CLICKHOUSE_TEST_USER` e `CLICKHOUSE_TEST_PASSWORD`. |
| Snowflake          | HTTPS, catálogo e console com modos de autenticação próprios                                              | Conta de teste com as variáveis `OPENIDEA_TEST_SNOWFLAKE_*` descritas na integração.                            |
| JDBC e DuckDB      | Drivers instalados localmente, catálogo e console. A variante DuckDB tem recursos próprios, como Explain. | Java 17+ e JAR correspondente. As integrações DuckDB usam `DUCKDB_JDBC_JAR`.                                    |

Os conectores de rede e JDBC exigem instâncias ou JARs de teste próprios. Esta rodada usa a fixture SQLite e as suítes frontend para verificar mudanças comuns do workbench. A presença de um teste na matriz indica um caminho de reprodução, e a versão de cada servidor deve constar quando a suíte for executada contra ele.

## Verificação no desktop

O build Tauri executou com WebKit e SQLite 3.54.1. Em uma janela lógica de 1024 × 700, o teste de conexão passou, a árvore abriu a tabela `orders` via teclado e a grade exibiu o conjunto paginado. O console e o arquivo `totals.sql` produziram os mesmos dois totais. A saída seguiu o arquivo ativo e manteve o foco no editor. Após recarregar a janela, a fonte, o console e o arquivo voltaram a aparecer. Os recentes SQL listaram tanto o arquivo quanto o console.

Amostras diagnósticas do desktop em debug, com pool aquecido e a mesma fixture. Os tempos incluem IPC e execução e excluem a renderização. São 20 amostras de cada operação após um aquecimento e resolução de relógio de 1 ms.

| Operação                                |    p50 |   p95 |
| --------------------------------------- | -----: | ----: |
| Listar tabelas e views em `main`        | ≤ 1 ms |  1 ms |
| Executar a consulta de totais           |  12 ms | 12 ms |
| Buscar a primeira página de 100 pedidos |   3 ms |  3 ms |

## Testes de regressão

- `pnpm typecheck`, `pnpm build` e a verificação de sintaxe e APIs de startup do Safari 15.4 passaram. A formatação e o lint dos arquivos alterados passaram.
- A suíte Vitest de banco, tela inicial, busca, layouts e compatibilidade passou. As alterações finais de barra, internacionalização e busca também passaram na rodada direcionada.
- `pnpm e2e 'e2e/(database|sql|welcomeProjectsLayout)' --project=chromium --workers=3` completou 84 testes. A regressão do novo modo verifica ativação, volta ao perfil padrão, explorador à primeira abertura, atalhos, filtro SQL e abertura da fonte por arquivo. Foram capturados comparativos em Islands Light e Dark no mesmo viewport, e o desktop foi inspecionado também em alto contraste a 1024 × 700.
