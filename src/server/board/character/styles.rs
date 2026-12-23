//! Styles in the user's own words, kept with the board. One that's removed isn't offered any more, but
//! the characters that have it keep it.

use crate::board::{Board, tag_name};
use crate::error::{Error, Result};
use crate::packs::{Look, Pack, Rendering};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A style of the user's own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct OwnStyle {
    pub id: String,
    pub name: String,
    /// What it looks like, in the user's words.
    pub description: String,
    /// Not offered any more. Characters that have it keep it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

/// Changes to a style of the user's own. Only the fields given are changed.
#[derive(Deserialize, Default, ToSchema)]
pub struct StylePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Stop offering it (characters that have it keep it), or offer it again.
    pub removed: Option<bool>,
}

impl OwnStyle {
    pub fn look(&self) -> Look {
        Look {
            rendering: Rendering {
                medium: format!("{}: {}", self.name, self.description),
                materials: "Skin, hair, fabric, leather and metal the way this style draws them, each still recognizable".into(),
                lighting: "Soft even lighting, the way this style shows it".into(),
                background: "Plain warm-white background".into(),
                camera: "Clear facial features, a clean silhouette, and readable clothing and accessories".into(),
            },
            interpretation: concat!(
                "rendering.medium is the style in the user's own words: follow it closely in every view, and where it conflicts with the other ",
                "rendering fields, it takes precedence. Translate selected traits into it while keeping each one recognizable at its specified ",
                "proportions and scale: age, build, skin tone, face and hair shape must still read as chosen. Use coherent anatomy and wearable ",
                "clothing.",
            ).into(),
            exclusions: vec!["Text, labels, watermarks, or decorative borders".into()],
        }
    }
}

impl Board {
    pub fn styles(&self) -> &[OwnStyle] {
        &self.index.styles
    }

    fn offered_styles(&self) -> impl Iterator<Item = &OwnStyle> {
        self.index.styles.iter().filter(|s| !s.removed)
    }

    /// `key`: an id, or a name.
    fn own_style(&self, key: &str) -> Option<&OwnStyle> {
        self.index.styles.iter().find(|s| s.id == key).or_else(|| self.offered_styles().find(|s| s.name.eq_ignore_ascii_case(key)))
    }

    /// The id of the style meant by `key`: an id, or a name.
    pub fn style_id(&self, pack: &Pack, key: &str) -> Result<String> {
        let key = key.trim();
        let built_in = pack.styles.iter().find(|s| s.id == key || s.label.eq_ignore_ascii_case(key)).map(|s| &s.id);
        built_in.or_else(|| self.own_style(key).map(|s| &s.id)).cloned().ok_or_else(|| {
            let all: Vec<&str> = pack.styles.iter().map(|s| s.id.as_str()).chain(self.offered_styles().map(|s| s.name.as_str())).collect();
            Error::invalid(format!("there's no style \"{key}\" (styles: {})", all.join(", ")))
        })
    }

    pub fn add_style(&mut self, pack: &Pack, name: &str, description: &str) -> Result<OwnStyle> {
        let style = OwnStyle { id: self.new_id(), name: name.into(), description: description.into(), removed: false };
        let style = self.checked(pack, style)?;
        self.index.styles.push(style.clone());
        self.changed_board();
        Ok(style)
    }

    pub fn update_style(&mut self, pack: &Pack, key: &str, patch: StylePatch) -> Result<OwnStyle> {
        let old = self.own_style(key.trim()).ok_or_else(|| Error::not_found(format!("there's no style of your own called \"{key}\"")))?.clone();
        let style = self.checked(pack, OwnStyle {
            name: patch.name.unwrap_or(old.name),
            description: patch.description.unwrap_or(old.description),
            removed: patch.removed.unwrap_or(old.removed),
            id: old.id,
        })?;
        let at = self.index.styles.iter().position(|s| s.id == style.id).unwrap();
        self.index.styles[at] = style.clone();
        self.changed_board();
        Ok(style)
    }

    fn checked(&self, pack: &Pack, s: OwnStyle) -> Result<OwnStyle> {
        let name = tag_name(&s.name).ok_or_else(|| Error::invalid("a style needs a name"))?;
        let description = s.description.trim().to_string();
        if description.is_empty() {
            return Err(Error::invalid("describe the style in words"));
        }
        let mut names = pack.styles.iter().map(|p| &p.label).chain(self.offered_styles().filter(|o| o.id != s.id).map(|o| &o.name));
        if !s.removed && names.any(|n| n.eq_ignore_ascii_case(&name)) {
            return Err(Error::invalid(format!("there's a style called \"{name}\" already")));
        }
        Ok(OwnStyle { name, description, ..s })
    }
}
