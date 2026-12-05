//! The one Postgres container a test run shares, and the clean-up that keeps
//! it from outliving the run.
//!
//! **One container per run, never one per test.** Every container makes Docker
//! create and later remove a virtual network interface (`veth…`). A suite that
//! started a container per test did that hundreds of times within minutes, and
//! desktop software took each change for a real network switch and dropped its
//! open connections (browsers reported `ERR_NETWORK_CHANGED`). Tests are
//! isolated by their own *database* instead (`helpers::create_isolated_database`),
//! so a run costs a single container however many tests it holds.
//!
//! The container is started with the Docker CLI rather than a library, because
//! every test runs on its own tokio runtime and a client bound to the first
//! test's runtime would die with it. A plain process and a plain `OnceLock`
//! have no such owner.
//!
//! A test binary has no "after all tests" hook, so removal cannot depend on
//! this process running any code at its end (it may be killed outright):
//!
//! - a small watcher process, detached from the terminal's process group,
//!   removes the container as soon as this process is gone, however it ended
//!   (normal exit, Ctrl-C, SIGTERM, SIGKILL, out of memory);
//! - the data directory is a tmpfs, so even a container that is left over
//!   keeps no volume on disk;
//! - every run also removes containers of earlier runs whose test process no
//!   longer exists, which catches a watcher that was itself killed (reboot).

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Marks a container as one of these tests', so the sweep never touches
/// anything else on the machine.
const TEST_CONTAINER_LABEL: &str = "zerf.integration-test";
/// The test process that owns the container, as `<pid namespace>/<pid>`.
const OWNER_LABEL: &str = "zerf.integration-test.owner";

/// The official Debian-based image. Its build includes lz4, which the
/// migrations need for TOAST compression; the Alpine variants do not.
/// It stays on 17: from 18 on the image keeps its data below
/// `/var/lib/postgresql/18`, outside the tmpfs mounted below.
const POSTGRES_IMAGE: &str = "postgres:17";
/// The superuser, password and database the tests connect with (see app.rs).
const POSTGRES_CREDENTIAL: &str = "postgres";
/// How long the container may take to accept connections (a first run also
/// pulls the image).
const START_TIMEOUT: Duration = Duration::from_secs(180);

/// The host port of the run's shared Postgres container. The first caller
/// starts it; every other caller (concurrent tests included) waits for that and
/// gets the same port. Panics when the container cannot be started, which
/// fails the tests with the reason.
pub fn shared_postgres_port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| {
        remove_leftovers_of_finished_runs();
        start_postgres_container()
    })
}

/// Start the container, wait until it accepts connections and hand it to a
/// watcher that removes it when this process ends. Returns its host port.
fn start_postgres_container() -> u16 {
    let run = Command::new("docker")
        .args(["run", "--detach"])
        .args(["--label", &format!("{TEST_CONTAINER_LABEL}=true")])
        .args([
            "--label",
            &format!(
                "{OWNER_LABEL}={}",
                owner_of_this_process().unwrap_or_default()
            ),
        ])
        // In memory: a test database is thrown away anyway, and a tmpfs leaves
        // no volume behind even when the container itself is left over.
        .args(["--tmpfs", "/var/lib/postgresql/data"])
        .args(["--env", &format!("POSTGRES_USER={POSTGRES_CREDENTIAL}")])
        .args(["--env", &format!("POSTGRES_PASSWORD={POSTGRES_CREDENTIAL}")])
        .args(["--env", &format!("POSTGRES_DB={POSTGRES_CREDENTIAL}")])
        // Loopback only, on a port Docker picks.
        .args(["--publish", "127.0.0.1::5432"])
        .arg(POSTGRES_IMAGE)
        // A test database is thrown away anyway, so durability only costs
        // time. The connection limit leaves room for every parallel test
        // (each pool holds up to 3) plus the admin connections.
        .args(["-c", "fsync=off", "-c", "max_connections=500"])
        .output()
        .expect("failed to run `docker`; is the Docker CLI installed?");
    assert!(
        run.status.success(),
        "failed to start the Postgres test container: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let container_id = String::from_utf8_lossy(&run.stdout).trim().to_string();

    // From here on the container must not outlive this process, even if
    // waiting for it fails below.
    spawn_watcher_that_removes_container(&container_id);

    wait_until_ready(&container_id);
    published_host_port(&container_id)
}

/// Poll until the real server (not the temporary one the image runs its
/// initialisation on, which listens on a socket only) answers on TCP.
fn wait_until_ready(container_id: &str) {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        let ready = Command::new("docker")
            .args(["exec", container_id, "pg_isready"])
            .args(["--host", "127.0.0.1", "--username", POSTGRES_CREDENTIAL])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if ready {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the Postgres test container did not become ready within {START_TIMEOUT:?}"
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The host port Docker published for the container's 5432.
fn published_host_port(container_id: &str) -> u16 {
    let output = Command::new("docker")
        .args(["port", container_id, "5432/tcp"])
        .output()
        .expect("failed to run `docker port`");
    // One line per bound address, e.g. `127.0.0.1:49153`.
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.rsplit_once(':')?.1.trim().parse().ok())
        .expect("could not read the published port of the Postgres test container")
}

/// Start a process that waits for this one to end and then removes the
/// container. It sits in its own process group: Ctrl-C goes to the terminal's
/// foreground group, and a watcher that died with the test run could not clean
/// up after it.
fn spawn_watcher_that_removes_container(container_id: &str) {
    let script = r#"
        while kill -0 "$1" 2>/dev/null; do sleep 1; done
        docker rm --force --volumes "$2" >/dev/null 2>&1
    "#;
    let spawned = Command::new("sh")
        .args(["-c", script, "sh"])
        .arg(std::process::id().to_string())
        .arg(container_id)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if spawned.is_err() {
        // Not fatal: the next run's sweep removes the container.
        eprintln!("warning: could not start the watcher that removes the Postgres test container");
    }
}

/// Remove the test containers whose owning test process no longer exists.
///
/// A container is only removed when its owner ran in this same PID namespace
/// and that PID is gone. A run in another namespace (a dev container sharing
/// the Docker daemon) cannot be checked from here and is left alone, and so is
/// every run still in progress, such as a second test run started in parallel.
/// Best effort: without the Docker CLI or `/proc` this does nothing, and the
/// tests run as before.
fn remove_leftovers_of_finished_runs() {
    let Some(own_owner) = owner_of_this_process() else {
        return;
    };
    let Some((own_namespace, _)) = own_owner.split_once('/') else {
        return;
    };
    let listing = Command::new("docker")
        .args([
            "ps",
            "--all",
            "--filter",
            &format!("label={TEST_CONTAINER_LABEL}"),
            "--format",
            &format!("{{{{.ID}}}} {{{{.Label \"{OWNER_LABEL}\"}}}}"),
        ])
        .output();
    let Ok(listing) = listing else {
        return;
    };
    if !listing.status.success() {
        return;
    }
    let orphaned: Vec<String> = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .filter_map(|line| {
            let (container_id, owner) = line.split_once(' ')?;
            let (namespace, pid) = owner.split_once('/')?;
            let owner_is_gone =
                namespace == own_namespace && !Path::new(&format!("/proc/{pid}")).exists();
            owner_is_gone.then(|| container_id.to_string())
        })
        .collect();
    if orphaned.is_empty() {
        return;
    }
    let _ = Command::new("docker")
        .args(["rm", "--force", "--volumes"])
        .args(&orphaned)
        .output();
}

/// This process as `<pid namespace>/<pid>`, or `None` where `/proc` is missing.
fn owner_of_this_process() -> Option<String> {
    let namespace = std::fs::read_link("/proc/self/ns/pid").ok()?;
    Some(format!(
        "{}/{}",
        namespace.to_string_lossy(),
        std::process::id()
    ))
}
