use super::{AppState, range};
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
            if peak_db >= 20.0 * (Limiter::CEILING as f64).log10() - 0.05 {
                warnings.push("it's so loud in places that it's turned down there (so as not to go past full scale): turn some volumes down".into());
            }
            if peak_db <= -60.0 {
                warnings.push("it's silent there".into());
            }
            Ok(LevelsOut { step, levels: lv, peak_db, warnings })
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }
}
