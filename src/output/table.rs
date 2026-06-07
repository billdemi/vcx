use colored::*;
use comfy_table::{Cell, ContentArrangement, Table};

use crate::core::diagnostic::*;
use crate::core::rule::ContextFile;
use crate::detect::scanner;

fn normalize_display_path(path: &str) -> String {
    path.replace('\\', "/")
}

fn relative_display_path(path: &std::path::Path, project_dir: &std::path::Path) -> String {
    let canonical_dir = std::fs::canonicalize(project_dir).unwrap_or(project_dir.to_path_buf());
    let canonical_file = std::fs::canonicalize(path).unwrap_or(path.to_path_buf());

    let rel_path = canonical_file
        .strip_prefix(&canonical_dir)
        .unwrap_or(path)
        .to_string_lossy();

    normalize_display_path(&rel_path)
}

/// Format scan results as a table
pub fn format_scan(files: &[ContextFile], project_dir: &std::path::Path) -> String {
    let mut table = Table::new();
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["Tool", "File", "Size", "Modified", "Status"]);

    for file in files {
        let rel_path = relative_display_path(&file.path, project_dir);

        let size = scanner::format_size(file.size_bytes);
        let modified = file
            .modified
            .as_ref()
            .map(|m| scanner::format_relative_time(m))
            .unwrap_or_else(|| "unknown".to_string());

        let status = if file.deprecated { "deprecated" } else { "ok" };

        table.add_row(vec![
            Cell::new(file.tool.display_name()),
            Cell::new(&rel_path),
            Cell::new(&size),
            Cell::new(&modified),
            Cell::new(status),
        ]);
    }

    // Add missing tools
    let detected = scanner::detected_tools(files);
    let missing = scanner::missing_tools(files);
    for tool in &missing {
        table.add_row(vec![
            Cell::new(tool.display_name()),
            Cell::new("(not found)"),
            Cell::new("-"),
            Cell::new("-"),
            Cell::new("missing"),
        ]);
    }

    let mut output = table.to_string();
    output.push_str(&format!(
        "\n\nFound {} context file(s) for {}/{} tools.",
        files.len(),
        detected.len(),
        detected.len() + missing.len(),
    ));

    output
}

/// Format lint diagnostics as text
pub fn format_lint(diagnostics: &[Diagnostic], project_dir: &std::path::Path) -> String {
    if diagnostics.is_empty() {
        return "No problems found.".to_string();
    }

    let mut output = String::new();

    for d in diagnostics {
        let rel_path = relative_display_path(&d.file, project_dir);

        let severity_str = match d.severity {
            Severity::Error => "error".red().bold().to_string(),
            Severity::Warning => "warn".yellow().bold().to_string(),
            Severity::Info => "info".blue().to_string(),
        };

        output.push_str(&format!(
            "{}:{}  {}  {}  {}\n",
            rel_path, d.line, severity_str, d.rule_id, d.message,
        ));

        if let Some(ref related) = d.related {
            let rel_related = relative_display_path(&related.file, project_dir);
            output.push_str(&format!(
                "  {}:{}  {}\n",
                rel_related, related.line, related.message,
            ));
        }

        output.push('\n');
    }

    // Summary
    let mut summary = LintSummary::default();
    for d in diagnostics {
        summary.add(d.severity);
    }
    output.push_str(&format!(
        "{} problem(s) ({} error, {} warning, {} info)\n",
        summary.total(),
        summary.errors,
        summary.warnings,
        summary.infos,
    ));

    output
}

/// Format status dashboard
pub fn format_status(
    files: &[ContextFile],
    diagnostics: &[Diagnostic],
    rule_count: usize,
    unique_rules: usize,
) -> String {
    let detected = scanner::detected_tools(files);
    let missing = scanner::missing_tools(files);

    let mut summary = LintSummary::default();
    for d in diagnostics {
        summary.add(d.severity);
    }

    // Health score: start at 100, subtract for issues
    let mut score: i32 = 100;
    score -= (summary.errors as i32) * 15;
    score -= (summary.warnings as i32) * 5;
    score -= (summary.infos as i32) * 1;
    if missing.len() > 2 {
        score -= 10;
    }
    let score = score.max(0).min(100) as usize;

    let bar_filled = score / 10;
    let bar_empty = 10 - bar_filled;
    let bar = format!("{}{}", "█".repeat(bar_filled), "░".repeat(bar_empty));

    let tools_str = detected
        .iter()
        .map(|t| t.display_name())
        .collect::<Vec<_>>()
        .join(", ");

    let missing_str = if missing.is_empty() {
        "none".to_string()
    } else {
        missing
            .iter()
            .map(|t| t.display_name())
            .collect::<Vec<_>>()
            .join(", ")
    };

    let duplicated = rule_count - unique_rules;

    format!(
        r#"VCX Context Health Report
═════════════════════════

Tools configured:  {} ({})
Tools missing:     {} ({})
Total rules:       {} ({} unique, {} duplicated)
Lint:              {} error, {} warning, {} info

Health score:      {}/100  ({})

Run `vcx lint` for details."#,
        detected.len(),
        tools_str,
        missing.len(),
        missing_str,
        rule_count,
        unique_rules,
        duplicated,
        summary.errors,
        summary.warnings,
        summary.infos,
        score,
        bar,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn normalizes_windows_separators_for_display() {
        assert_eq!(
            normalize_display_path(r".cursor\rules\typescript.mdc"),
            ".cursor/rules/typescript.mdc",
        );
    }

    #[test]
    fn formats_relative_paths_with_forward_slashes() {
        let project_dir = PathBuf::from("project");
        let file_path = project_dir
            .join(".cursor")
            .join("rules")
            .join("typescript.mdc");

        assert_eq!(
            relative_display_path(&file_path, &project_dir),
            ".cursor/rules/typescript.mdc",
        );
    }

    #[test]
    fn lint_output_normalizes_windows_style_paths() {
        let diagnostics = vec![Diagnostic {
            rule_id: "vcx/test".to_string(),
            severity: Severity::Warning,
            message: "mixed separators".to_string(),
            file: PathBuf::from(r".cursor\rules\typescript.mdc"),
            line: 10,
            related: Some(RelatedLocation {
                file: PathBuf::from(r".claude\settings.md"),
                line: 3,
                message: "related file".to_string(),
            }),
        }];

        let output = format_lint(&diagnostics, std::path::Path::new("."));

        assert!(output.contains(".cursor/rules/typescript.mdc:10"));
        assert!(output.contains(".claude/settings.md:3"));
    }
}
