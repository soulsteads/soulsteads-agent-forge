//! PostgreSQL settings over verified TLS, using a dedicated product owner.
#![forbid(unsafe_code)]

use crate::{
    database::{Database, Driver, Error, Operation, Record, MAX_DOCUMENT},
    product_settings::Product,
};
use rustls::{pki_types::ServerName, ClientConfig, RootCertStore};
use sha2::{Digest, Sha256};
use std::{io::Cursor, time::Duration};
use tokio::{task::JoinHandle, time::timeout};
use tokio_postgres::{
    config::{ChannelBinding, SslMode},
    Client, Config, IsolationLevel, Row, Transaction,
};
use tokio_postgres_rustls::MakeRustlsConnect;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
const COMMIT_TIMEOUT: Duration = Duration::from_secs(5);
const FORMAT: i64 = 1;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostgresProfile {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub password: String,
    #[serde(default)]
    pub ca_pem: Option<String>,
}

pub(crate) fn valid_destination(host: &str, port: u16, database: &str) -> bool {
    valid_host(host) && port != 0 && identifier(database)
}

pub(crate) fn valid_host(host: &str) -> bool {
    (1..=253).contains(&host.len())
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:-".contains(&b))
        && ServerName::try_from(host).is_ok()
}

impl PostgresProfile {
    pub fn validate(&self) -> Result<(), Error> {
        self.roots().map(|_| ())
    }

    fn roots(&self) -> Result<RootCertStore, Error> {
        if !valid_destination(&self.host, self.port, &self.database)
            || !(1..=4096).contains(&self.password.len())
            || self.password.contains('\0')
        {
            return Err(Error::Invalid);
        }
        let mut roots = RootCertStore::empty();
        if let Some(pem) = &self.ca_pem {
            if !(1..=64 * 1024).contains(&pem.len()) {
                return Err(Error::Invalid);
            }
            for item in rustls_pemfile::read_all(&mut Cursor::new(pem.as_bytes())) {
                let rustls_pemfile::Item::X509Certificate(cert) =
                    item.map_err(|_| Error::Invalid)?
                else {
                    return Err(Error::Invalid);
                };
                if roots.len() == 32 {
                    return Err(Error::Invalid);
                }
                roots.add(cert).map_err(|_| Error::Invalid)?;
            }
            if roots.is_empty() {
                return Err(Error::Invalid);
            }
        } else {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
        Ok(roots)
    }
}

pub(crate) fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 63
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

struct Namespace {
    product: &'static str,
    schema: String,
    role: String,
}

impl Namespace {
    fn new(product: Product) -> Self {
        let product = product.as_str();
        let schema = format!("soulsteads_{}_settings", product.replace('-', "_"));
        let role = format!("{schema}_owner");
        assert!(
            identifier(&schema) && identifier(&role),
            "fixed product identifiers must be bounded"
        );
        Self {
            product,
            schema,
            role,
        }
    }

    fn identity(&self) -> String {
        format!("\"{}\".store_identity", self.schema)
    }

    fn rows(&self) -> String {
        format!("\"{}\".settings", self.schema)
    }

    fn lock_key(&self) -> (i32, i32) {
        let digest = Sha256::digest(format!("soulsteads-config-postgres-v1\0{}", self.schema));
        let half = |start| {
            i32::from_be_bytes(
                digest[start..start + 4]
                    .try_into()
                    .expect("fixed digest slice"),
            )
        };
        (half(0), half(4))
    }
}

/// Exact role used by the client. Surfaces must show this role at enrollment.
pub fn role(product: Product) -> String {
    Namespace::new(product).role
}

struct Connection {
    client: Client,
    worker: JoinHandle<()>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

async fn connect(profile: &PostgresProfile, namespace: &Namespace) -> Result<Connection, Error> {
    // Embedded products share the ring-backed TLS stack and avoid provider-global state.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .map_err(|_| Error::Invalid)?
        .with_root_certificates(profile.roots()?)
        .with_no_client_auth();
    let mut config = Config::new();
    config.host(&profile.host)
        .port(profile.port)
        .dbname(&profile.database)
        .user(&namespace.role)
        .password(&profile.password)
        .application_name("soulsteads-config-store")
        .ssl_mode(SslMode::Require)
        .channel_binding(ChannelBinding::Require)
        .connect_timeout(CONNECT_TIMEOUT)
        .options(format!(
            "-c search_path={} -c statement_timeout=5000 -c lock_timeout=2000 -c idle_in_transaction_session_timeout=8000",
            namespace.schema
        ));
    let (client, connection) =
        timeout(CONNECT_TIMEOUT, config.connect(MakeRustlsConnect::new(tls)))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|error| {
                use std::error::Error as _;
                let mut source = error.source();
                while let Some(error) = source {
                    if error.is::<rustls::Error>() {
                        return Error::Unsafe;
                    }
                    source = error.source();
                }
                Error::Unavailable
            })?;
    let worker = tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(Connection { client, worker })
}

fn sql<T>(result: Result<T, tokio_postgres::Error>) -> Result<T, Error> {
    result.map_err(|_| Error::Unavailable)
}

fn field<T: for<'a> tokio_postgres::types::FromSql<'a>>(
    row: &Row,
    index: usize,
) -> Result<T, Error> {
    row.try_get(index).map_err(|_| Error::Incompatible)
}

async fn admit(
    tx: &Transaction<'_>,
    profile: &PostgresProfile,
    ns: &Namespace,
) -> Result<(), Error> {
    let binding = sql(tx
        .query_one(
            "SELECT pg_catalog.current_database()::text, pg_catalog.current_schema()::text,
            current_user::text, session_user::text,
            pg_catalog.current_schemas(false)::text[], pg_catalog.current_schemas(true)::text[]",
            &[],
        )
        .await)?;
    let schema: Option<String> = field(&binding, 1)?;
    if field::<String>(&binding, 0)? != profile.database
        || schema.as_deref() != Some(&ns.schema)
        || field::<String>(&binding, 2)? != ns.role
        || field::<String>(&binding, 3)? != ns.role
        || field::<Vec<String>>(&binding, 4)? != [ns.schema.as_str()]
        || field::<Vec<String>>(&binding, 5)? != ["pg_catalog", ns.schema.as_str()]
    {
        return Err(Error::Unsafe);
    }
    let grants = sql(tx.query_opt(
        "SELECT r.rolcanlogin AND NOT (r.rolsuper OR r.rolcreatedb OR r.rolcreaterole
             OR r.rolinherit OR r.rolreplication OR r.rolbypassrls)
         AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_auth_members a WHERE a.member=r.oid OR a.roleid=r.oid)
         AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_default_acl a WHERE a.defaclrole=r.oid)
         AND d.datdba<>r.oid AND pg_catalog.has_database_privilege(r.oid,d.oid,'CONNECT')
         AND NOT pg_catalog.has_database_privilege(r.oid,d.oid,'CREATE')
         AND NOT pg_catalog.has_database_privilege(r.oid,d.oid,'TEMP')
         AND n.nspowner=r.oid AND pg_catalog.has_schema_privilege(r.oid,n.oid,'CREATE')
         AND pg_catalog.has_schema_privilege(r.oid,n.oid,'USAGE')
         AND NOT EXISTS (SELECT 1 FROM pg_catalog.aclexplode(COALESCE(n.nspacl,pg_catalog.acldefault('n',n.nspowner))) a
             WHERE a.grantee<>n.nspowner)
         AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace other
             WHERE other.oid<>n.oid AND other.nspname NOT IN ('pg_catalog','information_schema','pg_toast')
             AND (pg_catalog.has_schema_privilege(r.oid,other.oid,'USAGE')
                  OR pg_catalog.has_schema_privilege(r.oid,other.oid,'CREATE')))
         AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_event_trigger WHERE evtenabled<>'D')
         AND EXISTS (SELECT 1 FROM pg_catalog.pg_stat_ssl WHERE pid=pg_catalog.pg_backend_pid() AND ssl)
         FROM pg_catalog.pg_roles r, pg_catalog.pg_database d, pg_catalog.pg_namespace n
         WHERE r.rolname=$1 AND d.datname=$2 AND n.nspname=$3",
        &[&ns.role, &profile.database, &ns.schema],
    ).await)?.ok_or(Error::Unsafe)?;
    if !field::<bool>(&grants, 0)? {
        return Err(Error::Unsafe);
    }
    Ok(())
}

/// Only the exact store's own heap tables and primary-key indexes are admitted.
/// Check the schema's catalog dependencies as well as its visible relations.
async fn inspect(tx: &Transaction<'_>, ns: &Namespace) -> Result<bool, Error> {
    let shape = sql(tx.query_one(
        "WITH n AS (SELECT oid, nspowner FROM pg_catalog.pg_namespace WHERE nspname=$1),
              c AS (SELECT c.* FROM pg_catalog.pg_class c, n WHERE c.relnamespace=n.oid),
              types AS (SELECT t.oid,t.typarray FROM pg_catalog.pg_type t JOIN c ON t.oid=c.reltype)
         SELECT
           ARRAY(SELECT relname::text || ':' || relkind::text FROM c ORDER BY relname),
           NOT EXISTS (SELECT 1 FROM c,n WHERE c.relowner<>n.nspowner OR c.relpersistence<>'p'
             OR c.relrowsecurity OR c.relforcerowsecurity OR c.relispartition OR c.reltablespace<>0 OR c.reloptions IS NOT NULL
             OR EXISTS (SELECT 1 FROM pg_catalog.aclexplode(c.relacl) a WHERE a.grantee<>c.relowner)
             OR EXISTS (SELECT 1 FROM pg_catalog.pg_attribute x CROSS JOIN LATERAL pg_catalog.aclexplode(x.attacl) a
                        WHERE x.attrelid=c.oid AND a.grantee<>c.relowner)
             OR EXISTS (SELECT 1 FROM pg_catalog.pg_inherits h WHERE h.inhrelid=c.oid OR h.inhparent=c.oid)
             OR EXISTS (SELECT 1 FROM pg_catalog.pg_trigger t WHERE t.tgrelid=c.oid)
             OR EXISTS (SELECT 1 FROM pg_catalog.pg_rewrite t WHERE t.ev_class=c.oid)
             OR EXISTS (SELECT 1 FROM pg_catalog.pg_policy p WHERE p.polrelid=c.oid)
             OR NOT EXISTS (SELECT 1 FROM pg_catalog.pg_am a WHERE a.oid=c.relam
                 AND ((c.relkind='r' AND a.amname='heap') OR (c.relkind='i' AND a.amname='btree'))))
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_type t,n WHERE t.typnamespace=n.oid
               AND (t.typowner<>n.nspowner OR t.oid NOT IN (SELECT oid FROM types UNION SELECT typarray FROM types)
                    OR EXISTS (SELECT 1 FROM pg_catalog.aclexplode(t.typacl) a WHERE a.grantee<>t.typowner)))
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend d,n
               WHERE d.refclassid='pg_catalog.pg_namespace'::pg_catalog.regclass AND d.refobjid=n.oid
               AND NOT ((d.classid='pg_catalog.pg_class'::pg_catalog.regclass AND d.objid IN (SELECT oid FROM c))
                    OR (d.classid='pg_catalog.pg_type'::pg_catalog.regclass
                        AND d.objid IN (SELECT oid FROM types UNION SELECT typarray FROM types))))",
        &[&ns.schema],
    ).await)?;
    if !field::<bool>(&shape, 1)? {
        return Err(Error::Incompatible);
    }
    let relations: Vec<String> = field(&shape, 0)?;
    if relations.is_empty() {
        return Ok(false);
    }
    if relations
        != [
            "settings:r",
            "settings_pkey:i",
            "store_identity:r",
            "store_identity_pkey:i",
        ]
    {
        return Err(Error::Incompatible);
    }
    check_layout(tx, ns).await?;
    let rows = sql(tx.query(
        &format!("SELECT singleton,format, CASE WHEN pg_catalog.octet_length(product)<=64 THEN product END FROM {} LIMIT 2", ns.identity()),
        &[],
    ).await)?;
    if rows.len() != 1
        || !field::<bool>(&rows[0], 0)?
        || field::<i64>(&rows[0], 1)? != FORMAT
        || field::<Option<String>>(&rows[0], 2)?.as_deref() != Some(ns.product)
    {
        return Err(Error::Incompatible);
    }
    Ok(true)
}

async fn check_layout(tx: &Transaction<'_>, ns: &Namespace) -> Result<(), Error> {
    let layout = sql(tx.query_one(
        "WITH tables AS (SELECT c.oid,c.relname FROM pg_catalog.pg_class c
            JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
            WHERE n.nspname=$1 AND c.relkind='r')
         SELECT
           ARRAY(SELECT t.relname::text || ':' || a.attname::text || ':' || pg_catalog.format_type(a.atttypid,a.atttypmod)
             FROM pg_catalog.pg_attribute a JOIN tables t ON t.oid=a.attrelid
             WHERE a.attnum>0 ORDER BY t.relname,a.attnum),
           NOT EXISTS (SELECT 1 FROM pg_catalog.pg_attribute a JOIN tables t ON t.oid=a.attrelid
             WHERE a.attnum>0 AND (a.attisdropped OR NOT a.attnotnull OR a.atthasdef
                OR a.attidentity<>'' OR a.attgenerated<>'' OR a.attinhcount<>0
                OR (a.attname='scope' AND a.attcollation<>'pg_catalog.\"C\"'::pg_catalog.regcollation))),
           (SELECT count(*)=2 AND bool_and(c.convalidated AND NOT c.condeferrable
              AND c.conkey=ARRAY[1]::smallint[]
              AND i.indrelid=t.oid AND i.indisprimary AND i.indisunique AND i.indisvalid AND i.indisready
              AND i.indnkeyatts=1 AND i.indnatts=1 AND i.indkey::text='1'
              AND i.indexprs IS NULL AND i.indpred IS NULL AND i.indoption::text='0'
              AND i.indcollation::text=CASE WHEN t.relname='settings'
                    THEN ('pg_catalog.\"C\"'::pg_catalog.regcollation::pg_catalog.oid)::text ELSE '0' END
              AND key.relname=t.relname::text || '_pkey'
              AND EXISTS (SELECT 1 FROM pg_catalog.pg_opclass operator
                  WHERE operator.oid=i.indclass[0] AND operator.opcdefault
                  AND operator.opcnamespace='pg_catalog'::pg_catalog.regnamespace
                  AND operator.opcname=CASE WHEN t.relname='settings' THEN 'text_ops' ELSE 'bool_ops' END))
             FROM pg_catalog.pg_constraint c JOIN tables t ON t.oid=c.conrelid
             LEFT JOIN pg_catalog.pg_index i ON i.indexrelid=c.conindid
             LEFT JOIN pg_catalog.pg_class key ON key.oid=c.conindid
             WHERE c.contype='p')
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c JOIN tables t ON t.oid=c.conrelid
             WHERE c.contype<>'p' AND NOT (c.contype='n' AND c.convalidated AND NOT c.condeferrable
               AND EXISTS (SELECT 1 FROM pg_catalog.pg_attribute a
                   WHERE a.attrelid=t.oid AND a.attnum>0 AND a.attnotnull AND c.conkey=ARRAY[a.attnum])))",
        &[&ns.schema],
    ).await)?;
    if field::<Vec<String>>(&layout, 0)?
        != [
            "settings:scope:text",
            "settings:revision:bigint",
            "settings:document:text",
            "store_identity:singleton:boolean",
            "store_identity:format:bigint",
            "store_identity:product:text",
        ]
        || !field::<bool>(&layout, 1)?
        || field::<Option<bool>>(&layout, 2)? != Some(true)
    {
        return Err(Error::Incompatible);
    }
    Ok(())
}

async fn initialize(tx: &Transaction<'_>, ns: &Namespace) -> Result<(), Error> {
    sql(tx.batch_execute(&format!(
        "SET LOCAL default_table_access_method='heap'; SET LOCAL default_tablespace='';
         CREATE TABLE {} (singleton pg_catalog.bool PRIMARY KEY, format pg_catalog.int8 NOT NULL, product pg_catalog.text NOT NULL);
         CREATE TABLE {} (scope pg_catalog.text COLLATE pg_catalog.\"C\" PRIMARY KEY, revision pg_catalog.int8 NOT NULL,
             document pg_catalog.text NOT NULL);", ns.identity(), ns.rows()
    )).await)?;
    sql(tx
        .execute(
            &format!(
                "INSERT INTO {} (singleton,format,product) VALUES (true,$1,$2)",
                ns.identity()
            ),
            &[&FORMAT, &ns.product],
        )
        .await)?;
    Ok(())
}

async fn record(
    tx: &Transaction<'_>,
    ns: &Namespace,
    scope: &str,
) -> Result<Option<Record>, Error> {
    let row = sql(tx.query_opt(
        &format!("SELECT revision,CASE WHEN pg_catalog.octet_length(document)<=$2 THEN document END FROM {} WHERE scope=$1", ns.rows()),
        &[&scope, &(MAX_DOCUMENT as i32)],
    ).await)?;
    row.map(|row| {
        let revision: i64 = field(&row, 0)?;
        let document = field::<Option<String>>(&row, 1)?.ok_or(Error::Incompatible)?;
        if revision <= 0 || crate::strict_json::parse_object(document.as_bytes()).is_err() {
            return Err(Error::Incompatible);
        }
        Ok(Record { revision, document })
    })
    .transpose()
}

/// Bind one verified connection profile and product to the common API.
/// Each operation verifies the server and namespace before accessing data.
pub fn database(profile: &PostgresProfile, product: Product) -> Database<'_> {
    Database::new(Postgres { profile, product })
}

struct Postgres<'a> {
    profile: &'a PostgresProfile,
    product: Product,
}

impl Driver for Postgres<'_> {
    fn read<'a>(&'a self, scope: &'a str) -> Operation<'a, Option<Record>> {
        Box::pin(read_record(self.profile, self.product, scope))
    }
    fn compare_and_set<'a>(
        &'a self,
        scope: &'a str,
        expected: Option<i64>,
        document: &'a str,
    ) -> Operation<'a, Record> {
        Box::pin(write_record(
            self.profile,
            self.product,
            scope,
            expected,
            document,
        ))
    }
}

// Compatibility for existing Platform users. New call sites select a
// database once and use its backend-independent methods.
pub async fn read(
    profile: &PostgresProfile,
    product: Product,
    scope: &str,
) -> Result<Option<Record>, Error> {
    database(profile, product).read(scope).await
}

async fn read_record(
    profile: &PostgresProfile,
    product: Product,
    scope: &str,
) -> Result<Option<Record>, Error> {
    let ns = Namespace::new(product);
    let mut connection = connect(profile, &ns).await?;
    timeout(OPERATION_TIMEOUT, async {
        let tx = sql(connection
            .client
            .build_transaction()
            .read_only(true)
            .isolation_level(IsolationLevel::RepeatableRead)
            .start()
            .await)?;
        admit(&tx, profile, &ns).await?;
        let saved = if inspect(&tx, &ns).await? {
            record(&tx, &ns, scope).await?
        } else {
            None
        };
        sql(tx.rollback().await)?;
        Ok(saved)
    })
    .await
    .map_err(|_| Error::Unavailable)?
}

pub async fn write(
    profile: &PostgresProfile,
    product: Product,
    scope: &str,
    expected: Option<i64>,
    document: &str,
) -> Result<Record, Error> {
    database(profile, product)
        .compare_and_set(scope, expected, document)
        .await
}

async fn write_record(
    profile: &PostgresProfile,
    product: Product,
    scope: &str,
    expected: Option<i64>,
    document: &str,
) -> Result<Record, Error> {
    let ns = Namespace::new(product);
    let mut connection = connect(profile, &ns).await?;
    let revision = expected.map_or(1, |revision| revision + 1);
    let tx = timeout(OPERATION_TIMEOUT, async {
        let tx = sql(connection.client.transaction().await)?;
        admit(&tx, profile, &ns).await?;
        let (a, b) = ns.lock_key();
        let lock = sql(tx.query_one("SELECT pg_catalog.pg_try_advisory_xact_lock($1,$2)", &[&a,&b]).await)?;
        if !field::<bool>(&lock, 0)? {
            return Err(Error::Conflict);
        }
        if !inspect(&tx, &ns).await? {
            if expected.is_some() {
                return Err(Error::Conflict);
            }
            initialize(&tx, &ns).await?;
        } else if record(&tx, &ns, scope).await?.as_ref().map(|record| record.revision) != expected {
            return Err(Error::Conflict);
        }
        let changed = if let Some(expected) = expected {
            sql(tx.execute(
                &format!("UPDATE {} SET revision=$2,document=$3 WHERE scope=$1 AND revision=$4", ns.rows()),
                &[&scope,&revision,&document,&expected],
            ).await)?
        } else {
            sql(tx.execute(
                &format!("INSERT INTO {} (scope,revision,document) VALUES ($1,$2,$3) ON CONFLICT (scope) DO NOTHING", ns.rows()),
                &[&scope,&revision,&document],
            ).await)?
        };
        if changed != 1 {
            return Err(Error::Conflict);
        }
        admit(&tx, profile, &ns).await?;
        if !inspect(&tx, &ns).await? || !record(&tx, &ns, scope).await?
            .is_some_and(|record| record.revision == revision && record.document == document)
        {
            return Err(Error::Incompatible);
        }
        Ok(tx)
    }).await.map_err(|_| Error::Unavailable)??;
    timeout(COMMIT_TIMEOUT, tx.commit())
        .await
        .map_err(|_| Error::Unconfirmed)?
        .map_err(|_| Error::Unconfirmed)?;
    Ok(Record {
        revision,
        document: document.into(),
    })
}
