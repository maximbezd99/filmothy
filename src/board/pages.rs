//! Pages: a board shows one at a time, and every item is on one.

use super::{Board, Page};
use crate::error::{Error, Result};
use std::collections::HashSet;

impl Board {
    /// Make sure there's at least one page and every item is on a page that exists.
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

    /// Find a page by id or (case-insensitive) name.
    pub fn find_page(&self, key: &str) -> Option<&Page> {
        let key = key.trim();
        self.index.pages.iter().find(|p| p.id == key).or_else(|| self.index.pages.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
    }

    /// The page id for a new item: the one asked for, or the first page.
    pub(super) fn page_for(&self, key: Option<&str>) -> Result<String> {
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => self.find_page(k).map(|p| p.id.clone()).ok_or_else(|| Error::invalid(format!("there's no page called \"{k}\""))),
            None => Ok(self.index.pages[0].id.clone()),
        }
    }

    /// A page's name as it's kept, if no other page (but `except`) has it.
    fn page_name(&self, name: &str, except: Option<&str>) -> Result<String> {
        let name: String = name.trim().chars().take(60).collect();
        let name = name.trim_end().to_string();
        if name.is_empty() {
            return Err(Error::invalid("a page needs a name"));
        }
        if self.index.pages.iter().any(|p| Some(p.id.as_str()) != except && p.name.eq_ignore_ascii_case(&name)) {
            return Err(Error::invalid(format!("there's already a page called \"{name}\"")));
        }
        Ok(name)
    }

    pub fn add_page(&mut self, name: &str) -> Result<Page> {
        let page = Page { id: self.new_id(), name: self.page_name(name, None)? };
        self.index.pages.push(page.clone());
        self.changed_board();
        Ok(page)
    }

    /// Rename a page (found by id or name).
    pub fn rename_page(&mut self, key: &str, name: &str) -> Result<Page> {
        let id = self.find_page(key).ok_or_else(|| Error::not_found("no such page"))?.id.clone();
        let name = self.page_name(name, Some(&id))?;
        let page = self.index.pages.iter_mut().find(|p| p.id == id).unwrap();
        page.name = name;
        let page = page.clone();
        self.changed_board();
        Ok(page)
    }

    /// Delete a page (found by id or name) and everything on it (files go to
    /// .trash/). The last page can't be deleted. -> how many items went with it.
    pub fn delete_page(&mut self, key: &str) -> Result<usize> {
        let id = self.find_page(key).ok_or_else(|| Error::not_found("no such page"))?.id.clone();
        if self.index.pages.len() == 1 {
            return Err(Error::invalid("a board needs at least one page"));
        }
        let ids: Vec<String> = self.index.items.iter().filter(|i| i.page == id).map(|i| i.id.clone()).collect();
        for item in &ids {
            self.delete(item)?;
        }
        self.index.pages.retain(|p| p.id != id);
        self.index.zones.retain(|z| z.page != id);
        self.changed_board();
        Ok(ids.len())
    }
}
