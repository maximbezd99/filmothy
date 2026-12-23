use super::{Board, Page};
use crate::error::{Error, Result};
use std::collections::HashSet;

fn page_name<'a>(name: &str, mut others: impl Iterator<Item = &'a str>) -> Result<String> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Error::invalid(if name.is_empty() { "a page needs a name" } else { "a page's name has at most 60 characters" }));
    }
    if others.any(|o| o.eq_ignore_ascii_case(&name)) {
        return Err(Error::invalid(format!("there's already a page called \"{name}\"")));
    }
    Ok(name)
}

/// Names for the pages of a new board.
pub fn page_names(names: &[String]) -> Result<Vec<String>> {
    names.iter().enumerate().map(|(n, name)| page_name(name, names[..n].iter().map(|o| o.trim()))).collect()
}

impl Board {
    pub(super) fn fix_pages(&mut self) -> bool {
        let mut changed = false;
        if self.index.pages.is_empty() {
            self.index.pages.push(Page::default_page());
            changed = true;
        }
        let first = self.index.pages[0].id.clone();
        let ids: HashSet<String> = self.index.pages.iter().map(|p| p.id.clone()).collect();
        for item in &mut self.index.items {
            if !ids.contains(&item.page) {
                item.page = first.clone();
                changed = true;
            }
        }
        changed
    }

    pub fn find_page(&self, key: &str) -> Option<&Page> {
        let key = key.trim();
        self.index.pages.iter().find(|p| p.id == key).or_else(|| self.index.pages.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
    }

    pub(super) fn page_for(&self, key: Option<&str>) -> Result<String> {
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => Ok(self.page_named(k).map_err(|e| Error::invalid(e.msg))?.id.clone()),
            None => Ok(self.index.pages[0].id.clone()),
        }
    }

    fn page_name(&self, name: &str, except: Option<&str>) -> Result<String> {
        page_name(name, self.index.pages.iter().filter(|p| Some(p.id.as_str()) != except).map(|p| p.name.as_str()))
    }

    /// The pages of a board that was just made, by names that were checked.
    pub fn start_with(&mut self, names: &[String]) {
        if names.is_empty() { return }
        self.index.pages = names.iter().map(|n| Page { id: self.new_id(), name: n.clone() }).collect();
        self.changed_board();
    }

    pub fn add_page(&mut self, name: &str) -> Result<Page> {
        let page = Page { id: self.new_id(), name: self.page_name(name, None)? };
        self.index.pages.push(page.clone());
        self.changed_board();
        Ok(page)
    }

    pub fn rename_page(&mut self, key: &str, name: &str) -> Result<Page> {
        let id = self.page_named(key)?.id.clone();
        let name = self.page_name(name, Some(&id))?;
        let page = self.index.pages.iter_mut().find(|p| p.id == id).unwrap();
        page.name = name;
        let page = page.clone();
        self.changed_board();
        Ok(page)
    }

    /// -> how many items went with it.
    pub fn delete_page(&mut self, key: &str) -> Result<usize> {
        let id = self.page_named(key)?.id.clone();
        if self.index.pages.len() == 1 {
            return Err(Error::invalid("a board needs at least one page"));
        }
        let ids: HashSet<String> = self.index.items.iter().filter(|i| i.page == id).map(|i| i.id.clone()).collect();
        self.delete_all(&ids)?;
        self.index.pages.retain(|p| p.id != id);
        self.index.zones.retain(|z| z.page != id);
        self.changed_board();
        Ok(ids.len())
    }
}
