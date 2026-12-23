use super::{AppState, range};
use crate::board::few;
use crate::error::{Error, Result};
use crate::media::render::{Levels, Limiter, levels};
use serde::Serialize;
use utoipa::ToSchema;

/// How loud a timeline is along the way.
#[derive(Serialize, ToSchema)]
pub struct LevelsOut {
    /// Seconds each stretch is long.
    pub step: f64,
    #[schema(value_type = Vec<Object>)]
    pub levels: Vec<Levels>,
    /// The loudest moment, in dB below full scale (about -0.2 at most: louder would be turned down there).
    pub peak_db: f64,
    /// What couldn't be heard, and why.
    pub warnings: Vec<String>,
}

const SILENT: f64 = -60.0;

fn at_ceiling(db: f64) -> bool {
    db >= 20.0 * (Limiter::CEILING as f64).log10() - 0.05
}

impl AppState {
    pub async fn timeline_levels(&self, id: &str, from: Option<f64>, to: Option<f64>, step: Option<f64>) -> Result<LevelsOut> {
        let media = self.media()?.clone();
        let (plan, warnings, _) = self.plan_for(id).await?;
        let frames = range(&plan, from, to)?;
        let step = step.unwrap_or(0.5).clamp(0.05, 60.0);
        tokio::task::spawn_blocking(move || {
            let (lv, missing) = levels(&media, &plan, frames, step).map_err(Error::internal)?;
            let peak_db = lv.iter().map(|l| l.peak_db).fold(-90.0, f64::max);
            let mut warnings = warnings;
            warnings.extend(missing);
            if at_ceiling(peak_db) {
                let loud: Vec<&Levels> = lv.iter().filter(|l| at_ceiling(l.peak_db)).collect();
                warnings.push(format!("it's so loud that it's turned down there (so as not to go past full scale) at second {}: turn some volumes down",
                    few(loud.into_iter(), |l| format!("{:.1}", l.t))));
            }
            if peak_db <= SILENT {
                warnings.push("it's silent there".into());
            } else if let Some(quiet) = lv.iter().rposition(|l| l.peak_db > SILENT).and_then(|n| lv.get(n + 1)) {
                warnings.push(format!("nothing is heard after {:.1} s", quiet.t));
            }
            Ok(LevelsOut { step, levels: lv, peak_db, warnings })
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }
}
