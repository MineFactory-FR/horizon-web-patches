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
        title: "Nouvel Ingénieur",
        description: "Rejoindre votre île industrielle sur la Map Îles.",
        title_en: "New Engineer",
        description_en: "Arrive on your industrial island in the Islands Map.",
        icon_item: "baf2:homestead_core",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_machine",
        title: "Première Machine",
        description: "Installer votre toute première machine automatisée.",
        title_en: "First Machine",
        description_en: "Place your very first automated machine.",
        icon_item: "baf2:burner_drill",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_belt",
        title: "Flux Continu",
        description: "Poser votre premier convoyeur sur l'île.",
        title_en: "Steady Flow",
        description_en: "Place your first conveyor belt on your island.",
        icon_item: "baf2:conveyor_belt",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_power",
        title: "Sous Tension",
        description: "Connecter un générateur ou un câble au réseau électrique.",
        title_en: "Live Current",
        description_en: "Connect a generator or coupler to your power grid.",
        icon_item: "baf2:generator",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:core_tier_2",
        title: "Révolution Industrielle",
        description: "Améliorer votre Homestead Core au Tier 2.",
        title_en: "Industrial Revolution",
        description_en: "Upgrade your Homestead Core to Tier 2.",
        icon_item: "baf2:electric_drill",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:core_tier_5",
        title: "Architecte Industriel",
        description: "Atteindre le Tier 5 du Homestead Core.",
        title_en: "Industrial Architect",
        description_en: "Reach Tier 5 on your Homestead Core.",
        icon_item: "baf2:moonstone",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:core_tier_s1",
        title: "Ère Stellaire",
        description: "Débloquer le palier Stellaire S1.",
        title_en: "Stellar Era",
        description_en: "Unlock Starwright Stage S1.",
        icon_item: "baf2:star_alloy",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:core_tier_a1",
        title: "Ère Atomique",
        description: "Débloquer le palier Atomique A1.",
        title_en: "Atomic Era",
        description_en: "Unlock Atomic Tier A1.",
        icon_item: "baf2:uranium_pellet",
        category: AchievementCategory::Island,
        frame: AchievementFrame::Challenge,
    },
    // --- The Wilds & Exploration (5) ---
    AchievementDef {
        id: "baf2:first_abyss_drop",
        title: "Plongeon dans l'Abysse",
        description: "Chuter depuis la Map Îles jusque dans The Wilds.",
        title_en: "Abyss Dive",
        description_en: "Drop from the Islands Map down into The Wilds.",
        icon_item: "baf2:drop_pad",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:enter_pvp_wilds",
        title: "Territoire Hostile",
        description: "Pénétrer dans un biome PvP de The Wilds.",
        title_en: "Hostile Territory",
        description_en: "Enter a PvP biome inside The Wilds.",
        icon_item: "baf2:voltite_cell",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:wilds_explorer",
        title: "Cartographe des Wilds",
        description: "Explorer au moins 4 biomes différents dans The Wilds.",
        title_en: "Wilds Cartographer",
        description_en: "Explore at least 4 distinct biomes in The Wilds.",
        icon_item: "baf2:ore_lens",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:mine_rare_ore",
        title: "Filon Précieux",
        description: "Extraire un minerai rare dans The Wilds.",
        title_en: "Precious Vein",
        description_en: "Harvest a rare ore vein in The Wilds.",
        icon_item: "minecraft:diamond",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:survive_wilds_reset",
        title: "Voyageur Cosmique",
        description: "Traverser une régénération complète de The Wilds.",
        title_en: "Cosmic Traveler",
        description_en: "Ride through a full cycle regeneration of The Wilds.",
        icon_item: "baf2:recall_beacon",
        category: AchievementCategory::Wilds,
        frame: AchievementFrame::Challenge,
    },
    // --- Haute Ingénierie (5) ---
    AchievementDef {
        id: "baf2:build_reactor",
        title: "Énergie Nucléaire",
        description: "Assembler ou lancer un Réacteur Nucléaire Minefactory.",
        title_en: "Nuclear Power",
        description_en: "Assemble or start a Minefactory Nuclear Reactor.",
        icon_item: "baf2:reactor_blueprint",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:build_battery",
        title: "Méga-Stockage",
        description: "Installer une structure de Batterie haute capacité.",
        title_en: "Mega Storage",
        description_en: "Build a high-capacity Battery multiblock.",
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
        title: "Centrale 100k Énergie",
        description: "Atteindre 100 000 E stockées sur votre île.",
        title_en: "100k Power Grid",
        description_en: "Store 100,000 E on your island grid.",
        icon_item: "baf2:power_coupler",
        category: AchievementCategory::Engineering,
        frame: AchievementFrame::Challenge,
    },
    AchievementDef {
        id: "baf2:star_forge",
        title: "Forge Stellaire",
        description: "Effectuer une livraison dans la Forge Stellaire.",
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
        description: "Visiter le Hub communautaire avec /hub ou /spawn.",
        title_en: "Hub Plaza",
        description_en: "Visit the community Hub using /hub or /spawn.",
        icon_item: "baf2:wireless_terminal",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_visit",
        title: "Bon Voisinage",
        description: "Visiter l'île d'un autre joueur après accord.",
        title_en: "Good Neighbor",
        description_en: "Visit another player's island.",
        icon_item: "baf2:sorting_gate",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:first_coop",
        title: "Esprit d'Équipe",
        description: "Créer une invitation ou rejoindre une île en Co-op.",
        title_en: "Team Spirit",
        description_en: "Create a Co-op invite or join a Co-op island.",
        icon_item: "baf2:machine_bench",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:first_trade",
        title: "Négociant Fiable",
        description: "Finaliser un échange atomique avec un autre joueur.",
        title_en: "Trusted Trader",
        description_en: "Complete an atomic trade with another player.",
        icon_item: "minecraft:emerald",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Goal,
    },
    AchievementDef {
        id: "baf2:first_tpa",
        title: "Téléportation Sociale",
        description: "Accepter ou utiliser un /tpa communautaire.",
        title_en: "Social Teleport",
        description_en: "Accept or use a community /tpa teleport.",
        icon_item: "baf2:homing_beacon",
        category: AchievementCategory::Community,
        frame: AchievementFrame::Task,
    },
    // --- Quêtes (2) ---
    AchievementDef {
        id: "baf2:first_quest",
        title: "Premier Contrat",
        description: "Compléter votre première quête Minefactory.",
        title_en: "First Contract",
        description_en: "Complete your first Minefactory quest.",
        icon_item: "baf2:tool_bench",
        category: AchievementCategory::Quests,
        frame: AchievementFrame::Task,
    },
    AchievementDef {
        id: "baf2:ten_quests",
        title: "Ingénieur Aguerri",
        description: "Compléter 10 quêtes Minefactory.",
        title_en: "Seasoned Engineer",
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

