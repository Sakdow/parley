//! The documents of Jira (Atlassian Document Format), from and to Markdown.

mod blocks;
mod inline;
mod write;

pub use blocks::to_markdown;
pub use write::to_document;
