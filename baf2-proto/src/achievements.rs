//! Modded Minefactory achievement definitions and toast payloads (`ADR-0012`).

use serde::{Deserialize, Serialize};

/// Modded Minefactory achievement frame style (`ADR-0012`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AchievementFrame {
    #[default]
    Task,
    Goal,
    Challenge,
}

/// High-level category for the modded Minefactory Achievements registry (`ADR-0012`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AchievementCategory {
    #[default]
    Island,
    Wilds,
    Engineering,
    Community,
    Quests,
}

impl AchievementCategory {
    pub const ALL: &'static [Self] = &[
        Self::Island,
        Self::Wilds,
        Self::Engineering,
        Self::Community,
        Self::Quests,
    ];

    pub fn label(self) -> &'static str {
        self.label_for(true)
    }

    pub fn label_for(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Self::Island, true) => "Île",
            (Self::Island, false) => "Island",
            (Self::Wilds, _) => "The Wilds",
            (Self::Engineering, true) => "Ingénierie",
            (Self::Engineering, false) => "Engineering",
            (Self::Community, true) => "Communauté",
            (Self::Community, false) => "Community",
            (Self::Quests, true) => "Quêtes",
            (Self::Quests, false) => "Quests",
        }
    }
}

/// Static definition of a native modded Minefactory achievement (`ADR-0012`).
#[derive(Clone, Copy, Debug)]
pub struct AchievementDef {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub title_en: &'static str,
    pub description_en: &'static str,
    pub icon_item: &'static str,
    pub category: AchievementCategory,
    pub frame: AchievementFrame,
}

impl AchievementDef {
    pub fn title_for(&self, fr: bool) -> &'static str {
        if fr { self.title } else { self.title_en }
    }

    pub fn description_for(&self, fr: bool) -> &'static str {
        if fr { self.description } else { self.description_en }
    }
}

/// Live achievement toast payload pushed to `baf2-ui` on unlock (`ADR-0012`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementToast {
    pub seq: u32,
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon_item: String,
    #[serde(default)]
    pub frame: AchievementFrame,
}

/// Complete registry of 25 native modded Minefactory achievements replacing vanilla advancements.
pub const BAF2_ACHIEVEMENTS: &[AchievementDef] = &[
    // --- Île & Progression (8) ---
    AchievementDef {
        id: "baf2:first_island",
        title: "Première Île",
        description: "Rejoindre ton île de départ.",
        title_en: "First Island",
        description_en: "Arrive on your starting island.",
        icon_item: "baf2:homestead_core",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_machine",
        title: "Première Machine",
        description: "Poser ta première machine.",
        title_en: "First Machine",
        description_en: "Place your first machine.",
        icon_item: "baf2:burner_drill",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_belt",
        title: "Flux Continu",
        description: "Poser ton premier convoyeur sur ton île.",
        title_en: "Steady Flow",
        description_en: "Place your first conveyor belt on your island.",
        icon_item: "baf2:conveyor_belt",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_power",
        title: "Sous Tension",
        description: "Brancher un générateur ou un coupleur sur le réseau.",
        title_en: "Live Current",
        description_en: "Connect a generator or coupler to your power grid.",
        icon_item: "baf2:generator",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:core_tier_2",
        title: "Révolution Industrielle",
        description: "Passer ton Cœur d'Île au Palier 2.",
        title_en: "Industrial Revolution",
        description_en: "Upgrade your Homestead Core to Tier 2.",
        icon_item: "baf2:electric_drill",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:core_tier_5",
        title: "Usine Avancée",
        description: "Atteindre le Palier 5 du Cœur d'Île.",
        title_en: "Advanced Factory",
        description_en: "Reach Tier 5 on your Homestead Core.",
        icon_item: "baf2:moonstone",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:core_tier_s1",
        title: "Ère Stellaire",
        description: "Débloquer le Stade Stellaire 1.",
        title_en: "Stellar Era",
        description_en: "Unlock Starwright Stage 1.",
        icon_item: "baf2:star_alloy",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:core_tier_a1",
        title: "Ère Atomique",
        description: "Débloquer le palier Atomique 1.",
        title_en: "Atomic Era",
        description_en: "Unlock Atomic Tier 1.",
        icon_item: "baf2:uranium_pellet",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Challenge,
    },
    // --- Les Wilds & Exploration (5) ---
    AchievementDef {
        id: "baf2:first_abyss_drop",
        title: "Saut dans les Wilds",
        description: "Descendre depuis ton île jusque dans les Wilds.",
        title_en: "Drop into The Wilds",
        description_en: "Drop from your island down into The Wilds.",
        icon_item: "baf2:drop_pad",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:enter_pvp_wilds",
        title: "Territoire Hostile",
        description: "Entrer dans une contrée PvP des Wilds.",
        title_en: "Hostile Territory",
        description_en: "Enter a PvP land in The Wilds.",
        icon_item: "baf2:voltite_cell",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:wilds_explorer",
        title: "Cartographe des Wilds",
        description: "Explorer au moins 4 contrées différentes dans les Wilds.",
        title_en: "Wilds Cartographer",
        description_en: "Explore at least 4 different lands in The Wilds.",
        icon_item: "baf2:ore_lens",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:mine_rare_ore",
        title: "Filon Précieux",
        description: "Récolter un minerai rare dans les Wilds.",
        title_en: "Precious Vein",
        description_en: "Harvest a rare ore vein in The Wilds.",
        icon_item: "minecraft:diamond",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:survive_wilds_reset",
        title: "Changement de Cycle",
        description: "Vivre une régénération complète des Wilds.",
        title_en: "Cycle Shift",
        description_en: "Stay through a full map reset of The Wilds.",
        icon_item: "baf2:recall_beacon",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Challenge,
    },
    // --- Haute Ingénierie (5) ---
    AchievementDef {
        id: "baf2:build_reactor",
        title: "Énergie Nucléaire",
        description: "Assembler ou lancer un Réacteur Nucléaire.",
        title_en: "Nuclear Power",
        description_en: "Assemble or start a Nuclear Reactor.",
        icon_item: "baf2:reactor_blueprint",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:build_battery",
        title: "Méga-Stockage",
        description: "Assembler une Batterie haute capacité.",
        title_en: "Mega Storage",
        description_en: "Build a high-capacity Battery.",
        icon_item: "baf2:charge_vault",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:build_collider",
        title: "Accélérateur de Particules",
        description: "Construire un Collisionneur de Particules.",
        title_en: "Particle Accelerator",
        description_en: "Build a Particle Collider.",
        icon_item: "baf2:collider",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:power_100k",
        title: "Réserve 100k ⚡",
        description: "Atteindre 100 000 ⚡ stockées sur ton île.",
        title_en: "100k Power Grid",
        description_en: "Store 100,000 ⚡ on your island grid.",
        icon_item: "baf2:power_coupler",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:star_forge",
        title: "Forge Stellaire",
        description: "Compléter une commande à la Forge Stellaire.",
        title_en: "Star Forge",
        description_en: "Complete a delivery at the Star Forge.",
        icon_item: "baf2:star_forge",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    // --- Communauté & Multijoueur (5) ---
    AchievementDef {
        id: "baf2:first_hub",
        title: "Place du Hub",
        description: "Aller au Hub avec /hub ou /spawn.",
        title_en: "Hub Plaza",
        description_en: "Visit the Hub with /hub or /spawn.",
        icon_item: "baf2:wireless_terminal",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_visit",
        title: "Bon Voisinage",
        description: "Visiter une autre île avec /visit.",
        title_en: "Good Neighbor",
        description_en: "Visit another island with /visit.",
        icon_item: "baf2:sorting_gate",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_coop",
        title: "Esprit d'Équipe",
        description: "Inviter quelqu'un ou rejoindre une île en Co-op.",
        title_en: "Team Spirit",
        description_en: "Create a Co-op invite or join a Co-op island.",
        icon_item: "baf2:machine_bench",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:first_trade",
        title: "Échange Validé",
        description: "Finaliser un échange via /trade.",
        title_en: "First Trade",
        description_en: "Complete a trade via /trade.",
        icon_item: "minecraft:emerald",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:first_tpa",
        title: "Téléportation",
        description: "Utiliser ou accepter une demande /tpa.",
        title_en: "Teleport",
        description_en: "Use or accept a /tpa request.",
        icon_item: "baf2:homing_beacon",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    // --- Quêtes (2) ---
    AchievementDef {
        id: "baf2:first_quest",
        title: "Premier Objectif",
        description: "Valider ta première quête Minefactory.",
        title_en: "First Objective",
        description_en: "Complete your first Minefactory quest.",
        icon_item: "baf2:tool_bench",
        category: AchievementCategory::Quests,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:ten_quests",
        title: "10 Quêtes",
        description: "Valider 10 quêtes Minefactory.",
        title_en: "10 Quests",
        description_en: "Complete 10 Minefactory quests.",
        icon_item: "baf2:nova_multitool",
        category: AchievementCategory::Quests,
        frame: AchievementFrame::Challenge,
    },
];

/// Looks up a modded achievement definition by its canonical ID.
pub fn achievement_def(id: &str) -> Option<&'static AchievementDef> {
    BAF2_ACHIEVEMENTS.iter().find(|a| a.id == id)
}

