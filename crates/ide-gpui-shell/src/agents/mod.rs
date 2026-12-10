//! The agents lane (wave 6b B2-B6): task store + tool window first,
//! then session stream, composer, settings pages, automations.
//! B2 owns the store; see execution-plan-6b.md.

pub mod assets;
pub mod automations;
pub mod changes;
pub mod composer;
pub mod composer_images;
pub mod custom;
pub mod home;
pub mod icons;
pub mod import_sessions;
pub mod list;
pub mod mcp;
pub mod memory;
pub mod model;
pub mod pickers;
pub mod plugins_market;
pub mod registry;
pub mod rollback;
pub mod schedules;
pub mod session;
pub mod shell_summary;
pub mod skills;
pub mod stream;
pub mod swarm;
pub mod swarm_graph;
pub mod swarm_pane;
