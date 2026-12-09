//! The Docker part of the Services tree (services/docker.tsx +
//! services/model.ts): one root per connection, its containers grouped by
//! Compose project, then `Dev Containers`, `Containers`, `Images`,
//! `Networks`, `Volumes` groups; one root per registry. The pane keeps a
//! [`DockerSnapshot`] per connection refreshed through `docker_snapshot`
//! (ops/docker.rs:85) and starts/stops containers through
//! `docker_container_op` (:91).
//!
//! This slice keeps the reference's default filters (`showStoppedContainers`,
//! `showUntaggedImages` on); the toggles, registries' actions and the detail
//! pane dashboards stay with their features.

use ide_docker::{DockerContainer, DockerSnapshot};
use std::collections::BTreeMap;

use super::services::ServiceItem;

/// model.ts:26 `DOCKER_KEY`: the local key of a connection's root node.
pub const DOCKER_KEY: &str = "docker";
/// docker.tsx:95 `DOCKER_PROVIDER`: the provider's id, the connection
/// root's key prefix.
pub const DOCKER_PROVIDER: &str = "docker";
/// docker.tsx:92 `REGISTRY_PREFIX`.
pub const REGISTRY_PREFIX: &str = "docker-registry:";

/// model.ts:70 `isRunning`.
pub fn is_running(c: &DockerContainer) -> bool {
    matches!(c.state.as_str(), "running" | "restarting" | "paused")
}

/// model.ts:76 `isDevContainer`.
pub fn is_dev_container(c: &DockerContainer) -> bool {
    c.labels.contains_key("devcontainer.local_folder")
        || c.labels.contains_key("com.intellij.devcontainer.id")
        || c.labels.contains_key("vsch.local.folder")
}

/// model.ts:339 `connectionKey`: `docker:{conn}`.
pub fn connection_key(conn: &str) -> String {
    format!("{DOCKER_PROVIDER}:{conn}")
}

/// model.ts:343 `treeKey`: the connection root for the local root node,
/// `docker:{conn}:{local}` below it.
pub fn tree_key(conn: &str, local: &str) -> String {
    if local == DOCKER_KEY { connection_key(conn) } else { format!("{}:{local}", connection_key(conn)) }
}

/// model.ts:351 `parseTreeKey`: the connection id and local key a tree key
/// encodes (a root key parses to the local root).
pub fn parse_tree_key(key: &str) -> Option<(String, String)> {
    let rest = key.strip_prefix(DOCKER_PROVIDER)?.strip_prefix(':')?;
    match rest.find(':') {
        Some(at) => Some((rest[..at].to_string(), rest[at + 1..].to_string())),
        None => Some((rest.to_string(), DOCKER_KEY.to_string())),
    }
}

/// model.ts:5 `GroupKind`, the fixed group order (model.ts:36 `GROUPS`).
pub const GROUPS: [&str; 5] = ["devContainers", "containers", "images", "networks", "volumes"];

/// The group's tx key (model.ts:36; the TS table's keys).
pub fn group_label(group: &str) -> &'static str {
    match group {
        "devContainers" => "Dev Containers",
        "containers" => "Containers",
        "images" => "Images",
        "networks" => "Networks",
        _ => "Volumes",
    }
}

/// model.ts `composeProjects`: one node per Compose project with its
/// containers, name-sorted, service order inside.
fn compose_projects(snap: &DockerSnapshot) -> Vec<(&str, Vec<&DockerContainer>)> {
    let mut projects: BTreeMap<&str, Vec<&DockerContainer>> = BTreeMap::new();
    for c in &snap.containers {
        if let Some(project) = &c.compose_project {
            projects.entry(project.as_str()).or_default().push(c);
        }
    }
    projects
        .into_iter()
        .map(|(project, mut containers)| {
            containers.sort_by(|a, b| {
                a.compose_service.as_deref().unwrap_or(&a.name).cmp(b.compose_service.as_deref().unwrap_or(&b.name))
            });
            (project, containers)
        })
        .collect()
}

/// The containers of one group (`groupChildren`, model.ts:134): dev
/// containers and plain containers exclude Compose members of each other's
/// sets.
fn group_containers<'a>(snap: &'a DockerSnapshot, group: &str) -> Vec<&'a DockerContainer> {
    match group {
        "devContainers" => {
            snap.containers.iter().filter(|c| c.compose_project.is_none() && is_dev_container(c)).collect()
        }
        "containers" => {
            snap.containers.iter().filter(|c| c.compose_project.is_none() && !is_dev_container(c)).collect()
        }
        _ => Vec::new(),
    }
}

/// model.ts:228 `nodeLabel` / :247 `nodeDetail` folded into the row item;
/// the caller passes the `{count}` translator for compose details.
fn container_item(conn: &str, c: &DockerContainer) -> ServiceItem {
    let detail = if c.compose_service.is_some() {
        format!("{} · {}", c.status, c.name)
    } else {
        format!("{} · {}", c.status, c.image)
    };
    ServiceItem {
        key: tree_key(conn, &format!("container:{}", c.id)),
        label: c.compose_service.clone().unwrap_or_else(|| c.name.clone()),
        detail: Some(detail),
        config_id: None,
        children: Vec::new(),
    }
}

/// docker.tsx:124 `dockerItems` over one connection's snapshot: the
/// connection root (its name, availability as detail), Compose projects,
/// then the five groups with their counts. `t` translates the group
/// labels (the TS table's keys).
pub type Translator<'a> = dyn Fn(&str, &[(&str, &str)]) -> String + 'a;

pub fn docker_items(conn: &str, name: &str, snap: Option<&DockerSnapshot>, t: &Translator) -> Vec<ServiceItem> {
    let Some(snap) = snap else {
        return vec![ServiceItem {
            key: connection_key(conn),
            label: name.to_string(),
            detail: None,
            config_id: None,
            children: Vec::new(),
        }];
    };
    let ready = matches!(snap.availability, ide_docker::DockerAvailability::Ready { .. });
    let mut children: Vec<ServiceItem> = Vec::new();
    for (project, containers) in compose_projects(snap) {
        let running = containers.iter().filter(|c| is_running(c)).count();
        children.push(ServiceItem {
            key: tree_key(conn, &format!("compose:{project}")),
            label: format!("Docker-compose: {project}"),
            detail: Some(format!("{running}/{} running", containers.len())),
            config_id: None,
            children: containers.iter().map(|c| container_item(conn, c)).collect(),
        });
    }
    for group in GROUPS {
        let (count, leaves): (usize, Vec<ServiceItem>) = match group {
            "images" => {
                let mut seen = std::collections::BTreeSet::new();
                let mut leaves = Vec::new();
                for image in &snap.images {
                    let key = format!("image:{}:{}", image.id, image.reference());
                    if seen.insert(key.clone()) {
                        leaves.push(ServiceItem {
                            key: tree_key(conn, &key),
                            label: image.reference(),
                            detail: Some(format!("{} · {}", image.size, image.created_since)),
                            config_id: None,
                            children: Vec::new(),
                        });
                    }
                }
                (snap.images.len(), leaves)
            }
            "volumes" => (
                snap.volumes.len(),
                snap.volumes
                    .iter()
                    .map(|v| ServiceItem {
                        key: tree_key(conn, &format!("volume:{}", v.name)),
                        label: v.name.clone(),
                        detail: Some(v.driver.clone()),
                        config_id: None,
                        children: Vec::new(),
                    })
                    .collect(),
            ),
            "networks" => (
                snap.networks.len(),
                snap.networks
                    .iter()
                    .map(|n| ServiceItem {
                        key: tree_key(conn, &format!("network:{}", n.id)),
                        label: n.name.clone(),
                        detail: Some(n.driver.clone()),
                        config_id: None,
                        children: Vec::new(),
                    })
                    .collect(),
            ),
            _ => {
                let containers = group_containers(snap, group);
                let leaves = containers.iter().map(|c| container_item(conn, c)).collect();
                (containers.len(), leaves)
            }
        };
        children.push(ServiceItem {
            key: tree_key(conn, &format!("group:{group}")),
            label: t(group_label(group), &[]),
            detail: (count > 0).then(|| count.to_string()),
            config_id: None,
            children: leaves,
        });
    }
    vec![ServiceItem {
        key: connection_key(conn),
        label: name.to_string(),
        detail: (!ready).then(|| "not running".to_string()),
        config_id: None,
        children,
    }]
}

/// docker.tsx:187 `resolveTarget` for container rows: the connection id and
/// container id a tree key selects, when it points at a container node.
pub fn container_of_key<'a>(
    snapshots: &'a BTreeMap<String, DockerSnapshot>,
    key: &str,
) -> Option<(String, &'a DockerContainer)> {
    let (conn, local) = parse_tree_key(key)?;
    let id = local.strip_prefix("container:")?;
    let snap = snapshots.get(&conn)?;
    let container = snap.containers.iter().find(|c| c.id == id)?;
    Some((conn, container))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_docker::{DockerAvailability, DockerContainer};

    fn container(id: &str, name: &str, state: &str, compose: Option<&str>) -> DockerContainer {
        DockerContainer {
            id: id.into(),
            name: name.into(),
            image: "img".into(),
            command: String::new(),
            state: state.into(),
            status: "Up".into(),
            ports: String::new(),
            created_at: String::new(),
            compose_project: compose.map(str::to_string),
            compose_service: None,
            compose_working_dir: None,
            compose_files: Vec::new(),
            mounts: Vec::new(),
            networks: Vec::new(),
            labels: BTreeMap::new(),
        }
    }

    fn snap(containers: Vec<DockerContainer>) -> DockerSnapshot {
        DockerSnapshot {
            availability: DockerAvailability::Ready {
                client_version: String::new(),
                server_version: String::new(),
                context: None,
            },
            executable: None,
            containers,
            images: Vec::new(),
            volumes: Vec::new(),
            networks: Vec::new(),
            errors: Vec::new(),
            global_args: Vec::new(),
        }
    }

    #[test]
    fn keys_roundtrip() {
        assert_eq!(connection_key("local"), "docker:local");
        assert_eq!(tree_key("local", DOCKER_KEY), "docker:local");
        assert_eq!(tree_key("local", "container:abc"), "docker:local:container:abc");
        assert_eq!(parse_tree_key("docker:local"), Some(("local".into(), DOCKER_KEY.into())));
        assert_eq!(parse_tree_key("docker:local:container:abc"), Some(("local".into(), "container:abc".into())));
        assert_eq!(parse_tree_key("run:type:cargo"), None);
    }

    #[test]
    fn items_group_compose_and_groups() {
        let s = snap(vec![
            container("c1", "web", "running", Some("shop")),
            container("c2", "db", "exited", Some("shop")),
            container("c3", "standalone", "running", None),
        ]);
        let items = docker_items("local", "Docker", Some(&s), &|key, _| key.to_string());
        assert_eq!(items.len(), 1);
        let root = &items[0];
        assert_eq!(root.label, "Docker");
        let keys: Vec<&str> = root.children.iter().map(|c| c.key.as_str()).collect();
        assert!(keys.contains(&"docker:local:compose:shop"));
        assert!(keys.contains(&"docker:local:group:containers"));
        let compose = root.children.iter().find(|c| c.key == "docker:local:compose:shop").unwrap();
        assert_eq!(compose.detail.as_deref(), Some("1/2 running"));
        assert_eq!(compose.children.len(), 2);
        let containers = root.children.iter().find(|c| c.key == "docker:local:group:containers").unwrap();
        assert_eq!(containers.detail.as_deref(), Some("1"));
        assert_eq!(containers.children.len(), 1);
        assert_eq!(containers.children[0].label, "standalone");
    }

    #[test]
    fn container_of_key_finds_the_container() {
        let mut snapshots = BTreeMap::new();
        snapshots.insert("local".to_string(), snap(vec![container("abc", "web", "running", None)]));
        let (conn, c) = container_of_key(&snapshots, "docker:local:container:abc").unwrap();
        assert_eq!(conn, "local");
        assert_eq!(c.name, "web");
        assert!(container_of_key(&snapshots, "docker:local:group:containers").is_none());
    }
}
