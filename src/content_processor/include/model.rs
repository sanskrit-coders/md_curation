//! Port of `md_curation.content_processor.include.model` (legacy `Include` builder).

#[derive(Debug, Clone, PartialEq)]
pub struct Include {
  pub url: String,
  pub field_names: Option<Vec<String>>,
  pub classes: Option<Vec<String>>,
  pub title: Option<String>,
  pub h1_level: Option<IncludeH1Level>,
  pub extra_attributes: String,
  pub include_title: Option<IncludeTitle>,
  pub collapsed: bool,
  pub unfilled: bool,
  pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IncludeH1Level {
  Int(i64),
  Str(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum IncludeTitle {
  Bool(bool),
  Str(String),
}

impl Default for Include {
  fn default() -> Self {
    Self {
      url: String::new(),
      field_names: None,
      classes: None,
      title: None,
      h1_level: Some(IncludeH1Level::Int(2)),
      extra_attributes: String::new(),
      include_title: None,
      collapsed: false,
      unfilled: false,
      body: Some(" ".to_string()),
    }
  }
}

impl Include {
  pub fn to_html_str(&self) -> String {
    let mut cls_tokens: Vec<String> = vec!["js_include".to_string()];
    if let Some(classes) = &self.classes {
      for c in classes {
        if !c.is_empty() && !cls_tokens.contains(c) {
          cls_tokens.push(c.clone());
        }
      }
    }
    if self.collapsed && !cls_tokens.iter().any(|c| c == "collapsed") {
      cls_tokens.push("collapsed".to_string());
    }
    let mut attrs: Vec<String> = vec![
      format!("class=\"{}\"", cls_tokens.join(" ")),
      format!("url=\"{}\"", self.url),
    ];
    if let Some(h1) = &self.h1_level {
      let v = match h1 {
        IncludeH1Level::Int(i) => format!("newLevelForH1=\"{i}\""),
        IncludeH1Level::Str(s) => format!("newLevelForH1=\"{s}\""),
      };
      attrs.push(v);
    }
    if self.title.as_deref() == Some("FILE_TITLE") {
      attrs.push("includeTitle=\"true\"".to_string());
    } else {
      if let Some(it) = &self.include_title {
        let v = match it {
          IncludeTitle::Bool(b) => if *b { "true" } else { "false" }.to_string(),
          IncludeTitle::Str(s) => s.clone(),
        };
        attrs.push(format!("includeTitle=\"{v}\""));
      }
      if let Some(title) = &self.title {
        attrs.push(format!("title=\"{title}\""));
      }
    }
    if let Some(fields) = &self.field_names {
      attrs.push(format!("fieldNames=\"{}\"", fields.join(",")));
    }
    if self.unfilled {
      attrs.push("unfilled".to_string());
    }
    let extra = self.extra_attributes.trim();
    if !extra.is_empty() {
      attrs.push(extra.to_string());
    }
    let body_str = self.body.as_deref().unwrap_or(" ");
    format!("<div {}>{body_str}</div>", attrs.join(" "))
  }
}
