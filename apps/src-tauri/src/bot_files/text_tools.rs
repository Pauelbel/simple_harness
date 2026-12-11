//! A text tool maps one string to another. Its steps have no filesystem or process API.
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

const LIMIT: usize = 8192;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextTool {
    pub description: String,
    steps: Vec<Step>,
    example: Example,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    input: String,
    expected: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    KeepLines { contains: String },
    TrimLines,
    SortLines,
    UniqueLines,
    Replace { from: String, to: String },
    CountLines,
}

pub(super) fn is_tool(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".tool.json"))
}

impl TextTool {
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > 16384 {
            return Err("Инструмент превышает 16 КБ.".into());
        }
        let tool: Self =
            serde_json::from_str(source).map_err(|e| format!("Проверьте JSON инструмента: {e}"))?;
        if tool.description.trim().is_empty()
            || tool.description.len() > 320
            || tool.steps.is_empty()
            || tool.steps.len() > 16
        {
            return Err("Укажите краткое описание до 320 байт и от 1 до 16 шагов.".into());
        }
        if tool.run(&tool.example.input)? != tool.example.expected {
            return Err("Результат проверочного примера отличается от example.expected.".into());
        }
        Ok(tool)
    }

    pub fn run(&self, input: &str) -> Result<String, String> {
        let oversized = "Текст на каждом шаге должен помещаться в 8192 байта.";
        if input.len() > LIMIT {
            return Err(oversized.into());
        }
        let mut text = input.to_owned();
        for step in &self.steps {
            text = match step {
                Step::KeepLines { contains } => text
                    .lines()
                    .filter(|l| l.contains(contains))
                    .collect::<Vec<_>>()
                    .join("\n"),
                Step::TrimLines => text.lines().map(str::trim).collect::<Vec<_>>().join("\n"),
                Step::SortLines => {
                    let mut lines: Vec<_> = text.lines().collect();
                    lines.sort_unstable();
                    lines.join("\n")
                }
                Step::UniqueLines => {
                    let mut seen = HashSet::new();
                    text.lines()
                        .filter(|line| seen.insert(*line))
                        .collect::<Vec<_>>()
                        .join("\n")
                }
                Step::Replace { from, to } => {
                    if from.is_empty() {
                        return Err("Для replace укажите непустое from.".into());
                    }
                    if text.len() + text.matches(from).count() * to.len().saturating_sub(from.len())
                        > LIMIT
                    {
                        return Err(oversized.into());
                    }
                    text.replace(from, to)
                }
                Step::CountLines => text.lines().count().to_string(),
            };
        }
        Ok(text)
    }
}
