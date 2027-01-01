//! Financial planning: budget, pots, wealth, goals and the breakdown of the portfolio.
//!
//! Agent first: everything the app can show or change is a tool in [`tools`]. The MCP server (`youfinance-mcp`) offers
//! these tools to an agent, and the app calls the very same ones through the `run_tool` command.
//!
//! [`store`] loads everything into a [`plan::Plan`]; the calculations are pure functions on it. Amounts are whole cents
//! ([`types::Money`]); parts of an amount stay fractional until they are shown.

pub mod bookings;
pub mod breakdown;
pub mod budget;
pub mod charts;
pub mod duplicates;
pub mod goals;
pub mod holdings;
pub mod import;
pub mod import_transactions;
pub mod inputs;
pub mod matching;
pub mod model;
pub mod names;
pub mod overview;
pub mod payday;
pub mod plan;
pub mod recurring;
pub mod reserve;
pub mod store;
pub mod taxes;
pub mod tools;
pub mod types;
pub mod views;
pub mod wealth;
