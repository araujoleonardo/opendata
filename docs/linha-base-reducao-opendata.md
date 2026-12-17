# T1 — Recorte e linha de base do OpenData

Referência de trabalho: `903a0fca3`. Medições locais de 17 de dezembro de 2026 em Linux x86_64, AMD Ryzen 5 5600GT, com 6 CPUs visíveis e 7.944 MiB de RAM. Ver [plano de redução](plano-reducao-opendata.md).

## Decisões

| Área                 | Estado                                                                                                                                                                                                                                |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Produto              | Foco exclusivo em gerenciamento de bancos, com edição SQL como parte do fluxo.                                                                                                                                                        |
| Agentes              | Preservar assistência para escrever, refatorar e executar consultas SQL.                                                                                                                                                              |
| MCP                  | Preservar a integração nativa de bancos e a configuração de servidores externos de banco. O primeiro servidor externo será escolhido em T9.                                                                                           |
| Abertura e navegação | A experiência única orientada a bancos é a proposta de T2. A execução de T2 depende da aprovação do mantenedor registrada com `needs-decision`.                                                                                       |
| Git e terminal       | Recorte recomendado para a primeira entrega: SQL e migrações continuam como arquivos editáveis. A interface de Git e o terminal genérico ficam fora da experiência dedicada. Retirada física em T5/T6 após confirmar os consumidores. |
| Plugins              | Preservar contratos e plugins usados em fluxos de banco até inventariar os consumidores em T5.                                                                                                                                        |
| Host remoto          | Desenvolvimento remoto genérico fica fora da primeira entrega proposta. Preservar acesso a servidores de banco pela rede e túneis SSH.                                                                                                |

## Medições

| Medida                                     | Resultado                                                                                                                                                                                                                                          |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Controle SQLite fora do aplicativo         | SQLite 3.45.1 via Python, fixture de 3.112.960 bytes. Primeira amostra 23,65 ms. Mediana de cinco amostras após a primeira 22,48 ms. Cada amostra mede execução e leitura de todas as linhas, com abertura da conexão fora da janela cronometrada. |
| Resultado esperado da consulta             | `(1, 50000, 7500150000)` e `(2, 50000, 7500000000)`.                                                                                                                                                                                               |
| Instalador DEB debug amd64, sem assinatura | `OpenData_0.1.60_amd64.deb`, 194.336.748 bytes (185,33 MiB). Gerado a partir do binário Tauri debug recompilado neste worktree.                                                                                                                    |
| Tempo do desktop até a primeira grade      | Mediana de **16,282 s**. Amostras de 27,396, 17,514, 16,282, 16,008 e 16,152 s.                                                                                                                                                                    |
| Memória do desktop após a primeira grade   | Mediana de **1.310.792 KiB** (1.280,1 MiB) da soma do RSS do processo principal e dos filhos WebKit. A soma de RSS pode contar páginas compartilhadas mais de uma vez.                                                                             |

O controle usa [seed.sql](../fixtures/database-workbench/seed.sql) e a consulta `SELECT * FROM order_totals ORDER BY customer_id;`. A grade exibiu os dois totais nas cinco partidas. A janela cronometrada vai do nascimento do processo, obtido por `/proc/<pid>/stat`, à confirmação da grade pela bridge Tauri. Inclui carregamento pelo Vite, espera da automação, abertura do projeto e execução SQL. É uma linha de base **desktop debug em WSLg**, com perfil XDG preparado, sem limpar caches do sistema. Os resultados não são uma medição de um pacote de produção instalado. Repetir a comparação na mesma máquina, com o mesmo perfil, modo de build e metodologia.

Os scripts, o log de amostras e o perfil estão em `target/t1-baseline/`. O DEB está em `target/debug/bundle/deb/OpenData_0.1.60_amd64.deb`.

## Perfil de atualização

O arquivo `target/t1-baseline/perfil-0.1.60-903a0fca3.tar.gz` foi gerado com o desktop OpenData 0.1.60 na revisão de referência, anterior às mudanças de redução. Contém o projeto SQLite sintético, uma fonte de projeto, uma fonte global, a pasta T1 Sources, o console SQL, o histórico e o armazenamento WebKit com a associação de `totals.sql` à fonte `t1-orders`. A associação foi conferida diretamente no armazenamento e o arquivo foi conferido pela listagem do tar.

Usar uma cópia para o teste de atualização em T7. O perfil referencia caminhos absolutos sob `/tmp/opendata-t1.r2WJwE/project` e o armazenamento WebKit da origem `http://localhost:21922`. Reproduzir esses valores ao restaurar a cópia ou adaptar as referências de forma consistente. O perfil SQLite não contém credenciais. A reconexão ao cofre será exercitada em T7 com uma conta descartável de um banco de teste. [Persistência de bancos](en/guide/database.mdx#where-settings-and-passwords-are-stored)
