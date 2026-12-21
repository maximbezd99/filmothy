//! The open board's generation log, as it's answered with.

use super::views::{file_url, files_url};
use super::{AppState, GenerationOut, GenerationsOut};
use crate::board::GenerationStatus;
use crate::error::Result;

impl AppState {
    pub async fn generations(&self) -> Result<GenerationsOut> {
        self.read(|b| {
            let gens = b.generations();
            let out = gens.iter().rev().map(|g| {
                let item = g.item.as_ref().and_then(|id| b.item(id));
                GenerationOut {
                    generation: g.clone(),
                    on_board: item.is_some(),
                    url: item.map(|i| file_url(i, b.stamp(i, true).filter(|_| i.kind != crate::board::Kind::Text).map(|s| s.version()).as_deref())),
                    poster_url: item.and_then(|i| i.poster.as_ref()).map(|p| files_url(p)),
                }
            }).collect();
            Ok(GenerationsOut {
                generations: out,
                total_cost: gens.iter().filter_map(|g| g.cost).sum(),
                count: gens.len(),
                failed: gens.iter().filter(|g| g.status == GenerationStatus::Failed).count(),
                running: gens.iter().filter(|g| g.status == GenerationStatus::Running).count(),
            })
        }).await
    }
}
