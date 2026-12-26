//! Native crafting planner. No account, price requests or live character reads.
//! All inputs and transitions are owned copies, including those from saved loot.
use super::Side;
mod comparison;
mod costs;
pub use comparison::{BuildComparison, Impact};
mod coverage;
pub use coverage::{Candidate, Coverage, Mechanic};
mod goals;
mod input;
mod library;
mod model;
mod odds;
mod progress;
mod proof;
mod recipe;
mod record;
mod report;
mod rolls;
mod simulation;
pub use simulation::{
    Distribution, MaterialUse, POLICY, Reason, Rehearsal, Results, Settings, TRIALS,
};
mod weights;
pub use odds::*;
pub use weights::Evidence as WeightEvidence;
mod route;
pub use costs::*;
pub use goals::*;
pub use input::{example, guard_json, item_from_copy, normal, read_item, socket_limit};
pub use library::{
    Base, CATALOG_REVISION, ESSENCE_REVISION, Hidden, Library, Modifier, REVISION, RULES, SWORD,
    alias, library,
};
pub use model::*;
pub use progress::*;
pub use proof::*;
pub use recipe::{Method, Recipe, ingredients, socket_effect};
pub use record::*;
pub use report::*;
pub use rolls::*;
pub use route::*;

#[cfg(test)]
mod odds_tests;
#[cfg(test)]
mod proofs;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walkthrough;
