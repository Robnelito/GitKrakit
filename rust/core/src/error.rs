//! Erreurs destinées à l'utilisateur : chacune porte un message déjà rédigé,
//! affiché tel quel par l'interface.

use std::fmt;

macro_rules! user_error {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(message: impl Into<String>) -> Self {
                Self(message.into())
            }

            pub fn message(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl std::error::Error for $name {}

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }
    };
}

user_error!(
    /// Erreur Git (commande refusée, conflit, dépôt invalide…).
    GitError
);
user_error!(
    /// Erreur de gestion des espaces de travail ou des dépôts récents.
    WorkspaceError
);
user_error!(
    /// Échec de la génération d'un message de commit via ACP.
    AcpError
);

pub type GitResult<T> = Result<T, GitError>;
