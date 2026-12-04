//! Database passwords. A stored password reaches psql in a variable, and,
//! better, OpenBao's database engine makes a user for each run: the agent
//! logs in with a user that did not exist before the command and does not
//! exist after it.
//!
//! The database is a real PostgreSQL, in a container built from the
//! Dockerfile below; the tutorial runs inside it.

use std::net::TcpStream;

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "database",
    about: "psql with a stored password, and with a database user made for one run",
    needs: &["psql"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "psql"),
        ("KEYHOLDER_DYNAMIC", "database/creds/readonly"),
    ],
    image: Some(DOCKERFILE),
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-stored",
            run: stored,
        },
        Case {
            id: "02-per-run",
            run: per_run,
        },
    ],
};

/// The machine of the tutorial: PostgreSQL listening on 127.0.0.1 with
/// password logins, an administrator and an application user, and the
/// unprivileged user `agent` who runs Keyholder.
const DOCKERFILE: &str = r#"FROM ubuntu:24.04
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends postgresql postgresql-client ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -m -s /bin/bash agent
USER postgres
ENV PATH=/usr/lib/postgresql/16/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN echo 'pw-fake-db-admin' > /tmp/admin.pw \
 && initdb --pgdata=/var/lib/postgresql/data --username=postgres --pwfile=/tmp/admin.pw --auth-local=trust --auth-host=scram-sha-256 >/dev/null \
 && rm /tmp/admin.pw \
 && echo "listen_addresses = '127.0.0.1'" >> /var/lib/postgresql/data/postgresql.conf \
 && pg_ctl --pgdata=/var/lib/postgresql/data --wait --silent start \
 && psql --quiet --command "CREATE ROLE app LOGIN PASSWORD 'pw-fake-db-app'" --command "CREATE DATABASE app OWNER app" \
 && pg_ctl --pgdata=/var/lib/postgresql/data --wait --silent stop
CMD ["postgres", "-D", "/var/lib/postgresql/data"]
"#;

const ADMIN_PASSWORD: &str = "pw-fake-db-admin";

/// What the agent's session may do besides reading the project's secrets:
/// ask for a database user, and give it back.
const POLICY: &str = r#"path "database/creds/readonly" { capabilities = ["read"] }
path "sys/leases/revoke" { capabilities = ["update"] }
"#;

const SESSION: &[&str] = &["my-project-read", "database"];

fn setup(t: &mut Ctx) -> Result<()> {
    t.wait_for("PostgreSQL", "bao.log", |_| {
        TcpStream::connect(("127.0.0.1", 5432)).is_ok()
    })?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    t.quiet(&t.admin(&["policy", "write", "database", "-"]).stdin(POLICY))?;
    Ok(())
}

/// The database administrator asks how many users the vault's engine has
/// made that still exist.
fn engine_users(t: &Ctx) -> String {
    let count = Cmd::new(
        "psql",
        &[
            "--host=127.0.0.1",
            "--username=postgres",
            "--dbname=app",
            "--tuples-only",
            "--no-align",
            "--command",
            "select count(*) from pg_roles where rolname like 'v-%'",
        ],
    )
    .env("PGPASSWORD", ADMIN_PASSWORD);
    t.run(&count)
        .map(|done| done.stdout.trim().to_owned())
        .unwrap_or_default()
}

fn stored(t: &mut Ctx) -> Result<()> {
    t.step("A stored database password reaches psql in a variable")?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/db",
        "PASSWORD=pw-fake-db-app",
    ])?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "keyholder_run",
            r#"{"command":"psql","args":["--host=127.0.0.1","--username=app","--dbname=app","--tuples-only","--no-align","--command","select current_user"],"env":{"PGPASSWORD":"{{vault://my-project/db/PASSWORD}}"}}"#,
        ],
    )
}

fn per_run(t: &mut Ctx) -> Result<()> {
    t.step("A database user made for one run, and gone after it")?;
    t.show_admin(&["secrets", "enable", "database"])?;
    t.show_as(
        "bao write database/config/app plugin_name=postgresql-database-plugin allowed_roles=readonly connection_url=postgresql://{{username}}:{{password}}@127.0.0.1:5432/app username=postgres password=<administrator password>",
        &t.admin(&[
            "write",
            "database/config/app",
            "plugin_name=postgresql-database-plugin",
            "allowed_roles=readonly",
            "connection_url=postgresql://{{username}}:{{password}}@127.0.0.1:5432/app",
            "username=postgres",
            &format!("password={ADMIN_PASSWORD}"),
        ]),
    )?;
    t.show_admin(&[
        "write",
        "database/roles/readonly",
        "db_name=app",
        "default_ttl=10m",
        "max_ttl=1h",
        r#"creation_statements=CREATE ROLE "{{name}}" LOGIN PASSWORD '{{password}}' VALID UNTIL '{{expiration}}'"#,
    ])?;
    let before = engine_users(t);
    t.note(&format!(
        "Users made by the engine that exist in the database before the run: {before}"
    ))?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"psql","args":["--host=127.0.0.1","--dbname=app","--tuples-only","--no-align","--command","select current_user"],"env":{"PGUSER":"{{bao://database/creds/readonly#username}}","PGPASSWORD":"{{bao://database/creds/readonly#password}}"}}"#,
        ],
    )?;
    let after = engine_users(t);
    t.note(&format!(
        "Users made by the engine that exist in the database after the run: {after}"
    ))?;
    t.note("psql printed the user it was logged in as: one OpenBao made for this run, shown by its reference. Keyholder revoked the lease when psql exited, and OpenBao dropped the user.")
}
