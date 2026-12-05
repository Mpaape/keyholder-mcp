//! The pages of the site, in the order of the navigation. Every page exists
//! in English (`docs/`) and in Brazilian Portuguese (`docs/pt-BR/`), under
//! the same path.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Pt];

    /// The value of the `lang` attribute.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pt => "pt-BR",
        }
    }

    /// Where the pages of this language are, under `docs/` and in the site.
    pub fn prefix(self) -> &'static str {
        match self {
            Lang::En => "",
            Lang::Pt => "pt-BR/",
        }
    }

    pub fn other(self) -> Lang {
        match self {
            Lang::En => Lang::Pt,
            Lang::Pt => Lang::En,
        }
    }

    /// The name of the language, in that language.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Pt => "Português",
        }
    }
}

pub struct Section {
    pub en: &'static str,
    pub pt: &'static str,
    pub pages: &'static [Page],
}

pub struct Page {
    /// The source, relative to the language's directory.
    pub path: &'static str,
    pub en: &'static str,
    pub pt: &'static str,
}

impl Section {
    pub fn title(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::Pt => self.pt,
        }
    }
}

impl Page {
    pub fn title(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::Pt => self.pt,
        }
    }

    /// The page's address in the site, relative to its root: a directory
    /// for every page, so links carry no file extension.
    pub fn url(&self, lang: Lang) -> String {
        let stem = self.path.trim_end_matches(".md");
        let dir = match stem.strip_suffix("index") {
            Some(parent) => parent.to_owned(),
            None => format!("{stem}/"),
        };
        format!("{}{dir}", lang.prefix())
    }
}

const fn page(path: &'static str, en: &'static str, pt: &'static str) -> Page {
    Page { path, en, pt }
}

pub const SECTIONS: &[Section] = &[
    Section {
        en: "Start",
        pt: "Começo",
        pages: &[
            page("index.md", "Home", "Início"),
            page("getting-started.md", "Getting started", "Começando"),
            page("console.md", "Console", "Console"),
            page("clients.md", "MCP clients", "Clientes MCP"),
            page("server.md", "Persistent vault", "Cofre persistente"),
        ],
    },
    Section {
        en: "Tutorials",
        pt: "Tutoriais",
        pages: &[
            page("tutorials/index.md", "All tutorials", "Todos os tutoriais"),
            page(
                "tutorials/personal.md",
                "A personal vault in one command",
                "Um cofre pessoal num comando",
            ),
            page("tutorials/quickstart.md", "Quickstart", "Início rápido"),
            page("tutorials/console.md", "The console", "O console"),
            page(
                "tutorials/access.md",
                "Temporary access",
                "Acesso temporário",
            ),
            page("tutorials/guardrails.md", "Guardrails", "Proteções"),
            page(
                "tutorials/masking.md",
                "Masking and its limit",
                "Mascaramento e seu limite",
            ),
            page(
                "tutorials/handover.md",
                "Handing over a secret",
                "Entregar um segredo no chat",
            ),
            page("tutorials/logins.md", "Logins", "Logins"),
            page(
                "tutorials/providers.md",
                "A password manager as the store",
                "Um gerenciador de senhas como cofre",
            ),
            page(
                "tutorials/vault-logins.md",
                "Logging in to the vault",
                "Login no cofre",
            ),
            page(
                "tutorials/engines.md",
                "Secrets made when they are used",
                "Segredos criados na hora do uso",
            ),
            page(
                "tutorials/database.md",
                "Database passwords",
                "Senhas de banco de dados",
            ),
            page(
                "tutorials/hashicorp-vault.md",
                "HashiCorp Vault as the vault",
                "O HashiCorp Vault como cofre",
            ),
            page(
                "tutorials/clis.md",
                "gh, the AWS CLI and gcloud",
                "gh, AWS CLI e gcloud",
            ),
            page(
                "tutorials/cloud.md",
                "Cloud credentials",
                "Credenciais de nuvem",
            ),
            page(
                "tutorials/server.md",
                "Persistent vault",
                "Cofre persistente",
            ),
        ],
    },
    Section {
        en: "Reference",
        pt: "Referência",
        pages: &[
            page("configuration.md", "Configuration", "Configuração"),
            page("windows-wsl.md", "Windows and WSL", "Windows e WSL"),
        ],
    },
    Section {
        en: "How it works",
        pt: "Como funciona",
        pages: &[
            page("architecture.md", "Architecture", "Arquitetura"),
            page("security.md", "Security model", "Modelo de segurança"),
            page("comparison.md", "How it compares", "Comparação"),
            page("spec.md", "Specification", "Especificação"),
        ],
    },
    Section {
        en: "Contributing",
        pt: "Contribuir",
        pages: &[
            page("development.md", "Development", "Desenvolvimento"),
            page("review.md", "Code review", "Revisão de código"),
        ],
    },
];

/// Every page, in reading order.
pub fn pages() -> impl Iterator<Item = &'static Page> {
    SECTIONS.iter().flat_map(|section| section.pages.iter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_a_directory_address() {
        let find = |path: &str| pages().find(|p| p.path == path).unwrap();
        assert_eq!(find("index.md").url(Lang::En), "");
        assert_eq!(find("index.md").url(Lang::Pt), "pt-BR/");
        assert_eq!(find("getting-started.md").url(Lang::En), "getting-started/");
        assert_eq!(find("tutorials/index.md").url(Lang::Pt), "pt-BR/tutorials/");
        assert_eq!(
            find("tutorials/quickstart.md").url(Lang::Pt),
            "pt-BR/tutorials/quickstart/"
        );
    }

    #[test]
    fn paths_are_distinct() {
        let mut paths: Vec<&str> = pages().map(|p| p.path).collect();
        let count = paths.len();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), count);
    }
}
