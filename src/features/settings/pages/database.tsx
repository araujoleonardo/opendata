/**
 * Database settings pages (DataGrip layout):
 * Database › Query Execution, Data Editor and Viewer, CSV Formats, Other
 * (SQL Dialects and SQL Resolution Scopes are contributed by `features/database`
 * into the same `Database` group).
 */
import type { PageSpec } from "./spec";

export const DATABASE_GROUP = "Database";

export const DATABASE_PAGES: PageSpec[] = [
  {
    id: "database.queryExecution",
    title: "Query Execution",
    group: DATABASE_GROUP,
    order: 301,
    projectScope: true,
    keywords: [
      "sql",
      "query",
      "execute",
      "console",
      "statement",
      "script",
      "timeout",
      "results",
      "in-editor",
      "unsafe",
      "delete",
      "drop",
    ],
    sections: [
      {
        title: "Execution",
        options: [
          {
            kind: "select",
            key: "database.executeScope",
            label: "When inside statement, execute",
            options: [
              { value: "statement", label: "Current statement" },
              { value: "all", label: "Whole script" },
              { value: "ask", label: "Ask what to execute" },
            ],
          },
          {
            kind: "toggle",
            key: "database.confirmUnsafeQueries",
            label: "Warn before executing unsafe queries",
            hint: "Ask for confirmation before running DELETE or UPDATE without a WHERE clause, DROP or TRUNCATE.",
          },
          {
            kind: "number",
            key: "database.queryTimeoutSec",
            label: "Query execution timeout",
            unit: "s",
            min: 0,
            max: 3600,
            hint: "0 disables the automatic timeout.",
          },
        ],
      },
      {
        title: "Output and Results",
        options: [
          {
            kind: "toggle",
            key: "database.inEditorResults",
            label: "Show query results in editor",
            hint: "Display result grids beneath the SQL statements that produced them instead of only in the Database Output tool window.",
          },
          {
            kind: "toggle",
            key: "database.openResultsInNewTab",
            label: "Open results in new tab",
          },
          {
            kind: "number",
            key: "database.maxResultTabs",
            label: "Maximum unpinned result tabs",
            min: 1,
            max: 50,
          },
        ],
      },
    ],
  },
  {
    id: "database.dataEditor",
    title: "Data Editor and Viewer",
    group: DATABASE_GROUP,
    order: 302,
    projectScope: true,
    keywords: ["grid", "table", "page size", "rows", "null", "sort", "order by", "submit", "edit"],
    sections: [
      {
        title: "Data Loading",
        options: [
          {
            kind: "number",
            key: "database.pageSize",
            label: "Limit page size to",
            unit: "rows",
            min: 10,
            max: 10000,
            hint: "Default number of rows fetched per page in table editors and query results.",
          },
          {
            kind: "toggle",
            key: "database.sortViaOrderBy",
            label: "Sort via ORDER BY",
            hint: "Re-query the database with ORDER BY when clicking a column header instead of sorting only the loaded page.",
          },
        ],
      },
      {
        title: "Editing and Display",
        options: [
          {
            kind: "text",
            key: "database.nullText",
            label: "NULL value text",
            placeholder: "NULL",
          },
          {
            kind: "toggle",
            key: "database.submitImmediately",
            label: "Submit changes immediately",
            hint: "Commit each edited cell right away instead of batching changes until Submit.",
          },
        ],
      },
    ],
  },
  {
    id: "database.csvFormats",
    title: "CSV Formats",
    group: DATABASE_GROUP,
    order: 303,
    projectScope: true,
    keywords: ["csv", "tsv", "delimiter", "separator", "header", "quote", "export", "import"],
    sections: [
      {
        title: "Default CSV Format",
        options: [
          {
            kind: "select",
            key: "database.csvDelimiter",
            label: "Value separator",
            options: [
              { value: ",", label: "Comma (,)" },
              { value: ";", label: "Semicolon (;)" },
              { value: "\t", label: "Tab (\\t)" },
              { value: "|", label: "Pipe (|)" },
            ],
          },
          {
            kind: "toggle",
            key: "database.csvFirstRowHeader",
            label: "First row is header",
          },
          {
            kind: "select",
            key: "database.csvQuoteValues",
            label: "Quote values",
            options: [
              { value: "whenNeeded", label: "When needed" },
              { value: "always", label: "Always" },
              { value: "never", label: "Never" },
            ],
          },
          {
            kind: "text",
            key: "database.csvNullText",
            label: "NULL value text in CSV",
            placeholder: "(empty)",
          },
        ],
      },
    ],
  },
  {
    id: "database.other",
    title: "Other",
    group: DATABASE_GROUP,
    order: 306,
    projectScope: true,
    keywords: ["history", "introspection", "catalog", "cache", "startup", "workspace"],
    sections: [
      {
        title: "History and Introspection",
        options: [
          {
            kind: "number",
            key: "database.historyLimit",
            label: "Query history limit",
            unit: "entries",
            min: 50,
            max: 10000,
          },
          {
            kind: "number",
            key: "database.autoIntrospectHours",
            label: "Refresh saved catalog after",
            unit: "hours",
            min: 1,
            max: 720,
            hint: "Mark saved database catalogs as stale and refresh on connect after this interval.",
          },
        ],
      },
      {
        title: "Startup",
        options: [
          {
            kind: "toggle",
            key: "database.openDefaultWorkspaceOnStartup",
            label: "Open default database workspace on startup",
            hint: "Skip the Welcome screen and open the default database workspace directly when no project is being reopened.",
          },
        ],
      },
    ],
  },
];
