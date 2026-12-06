#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    Cpu,
    Gpu,
}

pub struct Resource {
    pub id: &'static str,
    pub kind: &'static str,
    pub owner: &'static str,
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const RESOURCES: &[Resource] = &[
    Resource {
        id: "astronomy/catalog",
        kind: "Environment",
        owner: "Astronomy",
    },
    Resource {
        id: "astronomy/galaxies",
        kind: "Environment",
        owner: "Deep space",
    },
    Resource {
        id: "astronomy/lensed-clusters",
        kind: "Environment",
        owner: "Lensing",
    },
    Resource {
        id: "astronomy/world-catalog",
        kind: "Environment",
        owner: "Cosmos",
    },
    Resource {
        id: "navigation/journey",
        kind: "Control",
        owner: "Journey",
    },
    Resource {
        id: "astronomy/camera",
        kind: "Control",
        owner: "Camera",
    },
    Resource {
        id: "render/stellar-profile",
        kind: "Rendering resource",
        owner: "Render",
    },
    Resource {
        id: "astronomy/formation-catalog",
        kind: "Environment",
        owner: "Formation",
    },
    Resource {
        id: "astronomy/deep-field-library",
        kind: "Configuration",
        owner: "Deep field",
    },
    Resource {
        id: "astronomy/photographic-opening-field",
        kind: "Environment",
        owner: "Deep field",
    },
    Resource {
        id: "astronomy/formation-field",
        kind: "Environment",
        owner: "Deep field",
    },
    Resource {
        id: "tools/formation-studio",
        kind: "Authoring",
        owner: "Formation studio",
    },
    Resource {
        id: "tools/capture",
        kind: "Authoring",
        owner: "Capture",
    },
    Resource {
        id: "render/studio-backdrop",
        kind: "Effect",
        owner: "Formation studio",
    },
    Resource {
        id: "render/galaxy-profile",
        kind: "Rendering resource",
        owner: "Galaxy profile",
    },
    Resource {
        id: "render/galaxy-texture",
        kind: "Rendering resource",
        owner: "Galaxy texture",
    },
    Resource {
        id: "render/galaxy-volume",
        kind: "Rendering resource",
        owner: "Galaxy volume",
    },
    Resource {
        id: "render/cloud-density",
        kind: "Rendering resource",
        owner: "Formation",
    },
    Resource {
        id: "render/diffraction",
        kind: "Effect",
        owner: "Optics",
    },
    Resource {
        id: "animation/galaxy-motion",
        kind: "Animation",
        owner: "Motion",
    },
    Resource {
        id: "render/close-approach-deflection",
        kind: "Effect",
        owner: "Encounter",
    },
    Resource {
        id: "tools/blender-scene",
        kind: "Authoring",
        owner: "Space",
    },
    Resource {
        id: "application/window",
        kind: "Component",
        owner: "Window",
    },
    Resource {
        id: "application/particle-interface",
        kind: "Component",
        owner: "Interface",
    },
    Resource {
        id: "navigation/flight-guide",
        kind: "Control",
        owner: "Interface",
    },
    Resource {
        id: "navigation/section-menu",
        kind: "Control",
        owner: "Interface",
    },
    Resource {
        id: "navigation/section-submenu",
        kind: "Control",
        owner: "Interface",
    },
    Resource {
        id: "navigation/control-visibility",
        kind: "Control",
        owner: "Interface",
    },
    Resource {
        id: "navigation/shortcuts",
        kind: "Configuration",
        owner: "Shortcuts",
    },
    Resource {
        id: "documentation/mouse-controls",
        kind: "Documentation",
        owner: "Interface",
    },
    Resource {
        id: "display/interface-scale",
        kind: "Configuration",
        owner: "Interface settings",
    },
    Resource {
        id: "application/accessibility",
        kind: "Component",
        owner: "Accessibility",
    },
    Resource {
        id: "application/live-website",
        kind: "Component",
        owner: "Official",
    },
    Resource {
        id: "application/live-title-bar",
        kind: "Control",
        owner: "Official",
    },
    Resource {
        id: "distribution/browser-edition",
        kind: "Distribution",
        owner: "Web",
    },
    Resource {
        id: "documentation/in-app",
        kind: "Documentation",
        owner: "Interface",
    },
    Resource {
        id: "documentation/readme",
        kind: "Documentation",
        owner: "README.md",
    },
];

pub struct ModeRegistration {
    pub id: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    pub mode: ExecutionMode,
}

pub const EXECUTION_MODES: &[ModeRegistration] = &[
    ModeRegistration {
        id: "cpu",
        name: "CPU rasterizer",
        owner: "Cpu",
        mode: ExecutionMode::Cpu,
    },
    ModeRegistration {
        id: "gpu",
        name: "Direct3D 11 hardware renderer",
        owner: "Gpu",
        mode: ExecutionMode::Gpu,
    },
];

impl ExecutionMode {
    pub fn from_id(id: &str) -> Option<Self> {
        EXECUTION_MODES
            .iter()
            .find(|registration| registration.id == id)
            .map(|registration| registration.mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_identifiers_are_unique_and_modes_are_selectable() {
        for (index, resource) in RESOURCES.iter().enumerate() {
            assert!(resource.id.contains('/'));
            assert!(
                RESOURCES[..index]
                    .iter()
                    .all(|other| other.id != resource.id)
            );
        }
        for (index, registration) in EXECUTION_MODES.iter().enumerate() {
            assert_eq!(
                ExecutionMode::from_id(registration.id),
                Some(registration.mode)
            );
            assert!(
                EXECUTION_MODES[..index]
                    .iter()
                    .all(|other| other.mode != registration.mode)
            );
            assert!(
                EXECUTION_MODES[..index]
                    .iter()
                    .all(|other| other.id != registration.id)
            );
        }
        assert_eq!(ExecutionMode::from_id("warp"), None);
    }
}
