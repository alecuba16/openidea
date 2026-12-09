//! The Docker part of the Services tree (services/docker.tsx +
//! services/model.ts): one root per connection, its containers grouped by
//! Compose project, then `Dev Containers`, `Containers`, `Images`,
//! `Networks`, `Volumes` groups; one root per registry. The pane keeps a
//! [`DockerSnapshot`] per connection refreshed through `docker_snapshot`
//! (ops/docker.rs:85) and starts/stops containers through
//! `docker_container_op` (:91).
//!
//! This slice ports the filters (`showStoppedContainers`,
//! `showUntaggedImages`, model.ts:7 `DockerFilters`): docker.toggleStoppedContainers
//! and docker.toggleUntaggedImages flip them in the pane (index.ts:322/:331).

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

/// model.ts:7 `DockerFilters`: the tree's two visibility switches, both
/// on by default (model.ts:12 `DEFAULT_DOCKER_FILTERS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockerFilters {
    pub show_stopped_containers: bool,
    pub show_untagged_images: bool,
}

impl Default for DockerFilters {
    fn default() -> Self {
        Self { show_stopped_containers: true, show_untagged_images: true }
    }
}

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

/// model.ts `isUntaggedImage`: a `<none>` repository or tag.
fn is_untagged_image(image: &ide_docker::DockerImage) -> bool {
    image.repository == "<none>" || image.repository.is_empty() || image.tag == "<none>" || image.tag.is_empty()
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
fn compose_projects<'a>(snap: &'a DockerSnapshot, filters: &DockerFilters) -> Vec<(&'a str, Vec<&'a DockerContainer>)> {
    let mut projects: BTreeMap<&str, Vec<&DockerContainer>> = BTreeMap::new();
    for c in &snap.containers {
        if let Some(project) = &c.compose_project {
            projects.entry(project.as_str()).or_default().push(c);
        }
    }
    projects
        .into_iter()
        // groupChildren (model.ts:76): a hidden stopped row keeps a
        // Compose project while any member runs.
        .filter(|(_, containers)| filters.show_stopped_containers || containers.iter().any(|c| is_running(c)))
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
fn group_containers<'a>(snap: &'a DockerSnapshot, group: &str, filters: &DockerFilters) -> Vec<&'a DockerContainer> {
    let visible = |c: &DockerContainer| filters.show_stopped_containers || is_running(c);
    match group {
        "devContainers" => snap
            .containers
            .iter()
            .filter(|c| c.compose_project.is_none() && is_dev_container(c) && visible(c))
            .collect(),
        "containers" => snap
            .containers
            .iter()
            .filter(|c| c.compose_project.is_none() && !is_dev_container(c) && visible(c))
            .collect(),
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

pub fn docker_items(
    conn: &str,
    name: &str,
    snap: Option<&DockerSnapshot>,
    filters: &DockerFilters,
    t: &Translator,
) -> Vec<ServiceItem> {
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
    for (project, containers) in compose_projects(snap, filters) {
        let running = containers.iter().filter(|c| is_running(c)).count();
        // groupChildren (model.ts:110): the stopped filter rides a Compose
        // project's member rows too.
        let visible: Vec<&DockerContainer> =
            containers.iter().filter(|c| filters.show_stopped_containers || is_running(c)).copied().collect();
        children.push(ServiceItem {
            key: tree_key(conn, &format!("compose:{project}")),
            label: format!("Docker-compose: {project}"),
            detail: Some(format!("{running}/{} running", containers.len())),
            config_id: None,
            children: visible.iter().map(|c| container_item(conn, c)).collect(),
        });
    }
    for group in GROUPS {
        let (count, leaves): (usize, Vec<ServiceItem>) = match group {
            "images" => {
                // model.ts:135 groupCount: the untagged filter rides both
                // the count and the leaves.
                let visible: Vec<&ide_docker::DockerImage> =
                    snap.images.iter().filter(|i| filters.show_untagged_images || !is_untagged_image(i)).collect();
                let mut seen = std::collections::BTreeSet::new();
                let mut leaves = Vec::new();
                for image in &visible {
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
                (visible.len(), leaves)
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
                let containers = group_containers(snap, group, filters);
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

/// The Compose project a tree key selects (ops.ts composeAction's node):
/// its name and the label nodeLabel shows (`Docker-compose: {project}`),
/// with the project's containers off the snapshot.
pub fn compose_of_key(
    snapshots: &BTreeMap<String, DockerSnapshot>,
    key: &str,
) -> Option<(String, String, Vec<DockerContainer>)> {
    let (conn, local) = parse_tree_key(key)?;
    let project = local.strip_prefix("compose:")?;
    let snap = snapshots.get(&conn)?;
    let containers: Vec<DockerContainer> =
        snap.containers.iter().filter(|c| c.compose_project.as_deref() == Some(project)).cloned().collect();
    if containers.is_empty() {
        return None;
    }
    Some((conn, format!("Docker-compose: {project}"), containers))
}

/// The image a tree key selects (ops.ts `remove`'s image arm): its
/// connection and the image row, when the key points at an image node.
pub fn image_of_key<'a>(
    snapshots: &'a BTreeMap<String, DockerSnapshot>,
    key: &str,
) -> Option<(String, &'a ide_docker::DockerImage)> {
    let (conn, local) = parse_tree_key(key)?;
    let rest = local.strip_prefix("image:")?;
    let id = rest.split(':').next()?;
    let snap = snapshots.get(&conn)?;
    snap.images.iter().find(|i| i.id == id).map(|image| (conn, image))
}

/// The volume a tree key selects (ops.ts `remove`'s volume arm).
pub fn volume_of_key<'a>(
    snapshots: &'a BTreeMap<String, DockerSnapshot>,
    key: &str,
) -> Option<(String, &'a ide_docker::DockerVolume)> {
    let (conn, local) = parse_tree_key(key)?;
    let name = local.strip_prefix("volume:")?;
    let snap = snapshots.get(&conn)?;
    snap.volumes.iter().find(|v| v.name == name).map(|volume| (conn, volume))
}

/// The network a tree key selects (ops.ts `remove`'s network arm).
pub fn network_of_key<'a>(
    snapshots: &'a BTreeMap<String, DockerSnapshot>,
    key: &str,
) -> Option<(String, &'a ide_docker::DockerNetwork)> {
    let (conn, local) = parse_tree_key(key)?;
    let id = local.strip_prefix("network:")?;
    let snap = snapshots.get(&conn)?;
    snap.networks.iter().find(|n| n.id == id).map(|network| (conn, network))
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
        let items = docker_items("local", "Docker", Some(&s), &DockerFilters::default(), &|key, _| key.to_string());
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

    /// groupCount's stopped filter (model.ts:124-138): stopped rows
    /// leave the tree and a Compose project survives on a running member.
    #[test]
    fn stopped_filter_hides_stopped_rows() {
        let mut s = snap(vec![
            container("c1", "web", "running", Some("shop")),
            container("c2", "db", "exited", Some("shop")),
            container("c3", "standalone", "exited", None),
        ]);
        s.images = vec![
            ide_docker::DockerImage {
                id: "i1".into(),
                repository: "app".into(),
                tag: "1".into(),
                size: "1MB".into(),
                created_since: "2 days".into(),
            },
            ide_docker::DockerImage {
                id: "i2".into(),
                repository: "<none>".into(),
                tag: "<none>".into(),
                size: "2MB".into(),
                created_since: "3 days".into(),
            },
        ];
        let filters = DockerFilters { show_stopped_containers: false, show_untagged_images: true };
        let items = docker_items("local", "Docker", Some(&s), &filters, &|key, _| key.to_string());
        let root = &items[0];
        let compose = root.children.iter().find(|c| c.key == "docker:local:compose:shop").unwrap();
        assert_eq!(compose.children.len(), 1);
        assert_eq!(compose.children[0].label, "web");
        let containers = root.children.iter().find(|c| c.key == "docker:local:group:containers").unwrap();
        // A zero count keeps the group bare (model.ts `count || null`).
        assert_eq!(containers.detail, None);
        assert!(containers.children.is_empty());
        let images = root.children.iter().find(|c| c.key == "docker:local:group:images").unwrap();
        assert_eq!(images.detail.as_deref(), Some("2"));
    }

    /// The untagged filter (model.ts:135): dangling images leave the
    /// group's count and rows.
    #[test]
    fn untagged_filter_hides_dangling_images() {
        let mut s = snap(vec![]);
        s.images = vec![
            ide_docker::DockerImage {
                id: "i1".into(),
                repository: "app".into(),
                tag: "1".into(),
                size: "1MB".into(),
                created_since: "2 days".into(),
            },
            ide_docker::DockerImage {
                id: "i2".into(),
                repository: "<none>".into(),
                tag: "<none>".into(),
                size: "2MB".into(),
                created_since: "3 days".into(),
            },
        ];
        let filters = DockerFilters { show_stopped_containers: true, show_untagged_images: false };
        let items = docker_items("local", "Docker", Some(&s), &filters, &|key, _| key.to_string());
        let images = &items[0].children.iter().find(|c| c.key == "docker:local:group:images").unwrap();
        assert_eq!(images.detail.as_deref(), Some("1"));
        assert_eq!(images.children.len(), 1);
        assert_eq!(images.children[0].label, "app:1");
    }

    /// compose_of_key / image_of_key: the node resolvers the ops take.
    #[test]
    fn node_resolvers_read_the_snapshot() {
        let mut s = snap(vec![container("c1", "web", "running", Some("shop"))]);
        s.images = vec![ide_docker::DockerImage {
            id: "img1".into(),
            repository: "app".into(),
            tag: "1".into(),
            size: "1MB".into(),
            created_since: "2 days".into(),
        }];
        let mut snapshots = BTreeMap::new();
        snapshots.insert("local".to_string(), s);
        let (conn, label, containers) = compose_of_key(&snapshots, "docker:local:compose:shop").unwrap();
        assert_eq!(conn, "local");
        assert_eq!(label, "Docker-compose: shop");
        assert_eq!(containers.len(), 1);
        assert!(compose_of_key(&snapshots, "docker:local:compose:gone").is_none());
        let (conn, image) = image_of_key(&snapshots, "docker:local:image:img1:app:1").unwrap();
        assert_eq!(conn, "local");
        assert_eq!(image.reference(), "app:1");
        assert!(image_of_key(&snapshots, "docker:local:container:c1").is_none());
    }
}
