//! What is on a page, for formats that are made of pages.

/// A document, as a list of what comes one below the other.
#[derive(Debug, Clone, Default)]
pub struct Paper {
    /// What it is called.
    pub title: String,
    /// Who wrote it.
    pub author: String,
    /// What is in it.
    pub blocks: Vec<Block>,
}

/// One thing on a page.
#[derive(Debug, Clone)]
pub enum Block {
    /// A heading.
    Heading(String),
    /// A paragraph.
    Text(String),
    /// Rows of cells. The first row is the heading.
    Table(Vec<Vec<String>>),
    /// Lines to sign on, each with what is written under it.
    Sign(Vec<String>),
    /// The rest starts on a new page.
    Page,
}

impl Paper {
    /// Reads a small part of Markdown: `# title`, `## heading`, tables with `|`,
    /// paragraphs, `---` for a new page and `___ Name` for a line to sign on.
    pub fn read(author: &str, text: &str) -> Self {
        let mut out = Self {
            author: author.into(),
            ..Self::default()
        };
        for part in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
            let block = if let Some(title) = part.strip_prefix("# ") {
                out.title = title.into();
                continue;
            } else if let Some(heading) = part.strip_prefix("## ") {
                Block::Heading(heading.into())
            } else if part == "---" {
                Block::Page
            } else if part.starts_with("___ ") {
                let names = part.lines().filter_map(|line| line.strip_prefix("___ "));
                Block::Sign(names.map(str::to_owned).collect())
            } else if part.starts_with('|') {
                let cells = |line: &str| {
                    let line = line.trim().trim_matches('|');
                    line.split('|').map(|cell| cell.trim().to_owned()).collect()
                };
                let rows = part.lines().filter(|line| !line.starts_with("|-"));
                Block::Table(rows.map(cells).collect())
            } else {
                Block::Text(part.replace('\n', " "))
            };
            out.blocks.push(block);
        }
        out
    }
}

/// Whether a cell has a number in it, which goes to the right.
pub fn is_number(cell: &str) -> bool {
    let cell = cell.trim();
    cell.contains(|c: char| c.is_ascii_digit())
        && cell
            .chars()
            .all(|c| c.is_ascii_digit() || ",.-% ".contains(c))
}
