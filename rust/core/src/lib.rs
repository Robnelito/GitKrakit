//! Couche métier de GitKrakit, sans aucune dépendance d'interface :
//! accès Git (via le binaire `git`), mise en page du graphe, diff côte à
//! côte, Git Flow, espaces de travail, préférences et messages de commit
//! générés par un agent ACP.

pub mod acp;
pub mod backend;
pub mod command;
pub mod diff;
pub mod error;
pub mod gitflow;
pub mod graph;
pub mod instance;
pub mod paths;
pub mod preferences;
pub mod workspace;

/// Version de l'application, lue dans gitkrakit/__init__.py au build.
pub const VERSION: &str = env!("GITKRAKIT_VERSION");

pub use backend::{CommitInfo, FileStatus, GitBackend, RefsSnapshot, UnpushedInfo};
pub use command::split_command;
pub use diff::{parse_unified_diff, DiffKind, DiffRow};
pub use error::{AcpError, GitError, WorkspaceError};
pub use gitflow::{GitFlow, GitFlowConfig, GitFlowStatus};
pub use graph::{GraphLayout, GraphNode, PENDING_PUSH_SHA};
pub use workspace::{Workspace, WorkspaceManager};
