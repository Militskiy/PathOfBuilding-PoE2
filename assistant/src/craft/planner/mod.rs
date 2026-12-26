//! Native crafting planner. No account, price requests or live character reads.
//! All inputs and transitions are owned copies, including those from saved loot.
use super::Side;
mod costs;
mod goals;
mod input;
mod library;
mod model;
mod proof;
mod recipe;
mod report;
pub use costs::*;
pub use goals::*;
pub use input::{example, guard_json, item_from_copy, normal, read_item, socket_limit};
pub use library::{
    Base, ESSENCE_REVISION, Library, Modifier, REVISION, RULES, SWORD, alias, library,
};
pub use model::*;
pub use proof::*;
pub use recipe::{Method, Recipe, ingredients, socket_effect};
pub use report::*;

#[cfg(test)]
mod proofs;
#[cfg(test)]
mod tests;
