# Workstream Cogtopia Quests P0 — progression de quêtes par joueur

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/cogtopiaquests-p0` (itéré) et `/work/cogtopiaquests-final2`
(paquet final construit depuis l'arborescence livrée)
Statut : **P0 livré et validé au niveau SDK/paquet. Aucune GUI, aucun
convertisseur de données, aucun code ni asset FTB, aucune récompense en item.**

## 1. Résumé

`mods/cogtopiaquests` remplace la partie **progression de quêtes** de FTB Quests
par un projet natif Horizon propre. Il compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un attachment `cogtopiaquests:quests` sur `Holder::Player`, codec NBT
  versionné et validé, `copy_on_death = true` ;
- un état `QuestsState` : `active`, `completed`, `claimed` (ensembles triés)
  et `progress` (map id -> u32 bornée) ;
- un catalogue Rust compilé de trois quêtes (`first_steps`, `team_player`,
  `power_on`) avec titre, description, cible et texte de récompense ;
- les commandes joueur `/quest list|start|progress|complete|claim`, toutes de
  niveau 0 ;
- **16 tests unitaires**, dont 5 passent par `mod_api::testing::FakeHost` et un
  vérifie en plus l'isolation des holders avec un store local.

Il ne contient **aucune GUI, aucun convertisseur FTB, aucun hook de gameplay
automatique, aucun bloc/item, et aucune récompense payée**. Le README et ce
rapport le disent sans ambiguïté : c'est un système honnête de persistance et de
commandes, pas encore un remplacement jouable de FTB Quests.

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (source extraite, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers le
projet d'itération puis vers `/work/cogtopiaquests-final2`. Le Vault ne contient
ni `.horizon`, ni `target`, ni `.hmod`, ni `Cargo.lock`.

## 3. Arborescence livrée

```
mods/cogtopiaquests/
├── horizon-mod.toml      id = cogtopiaquests, version = 0.1.0, side = both
├── Cargo.toml
├── src/lib.rs            modèle, catalogue, NBT, commandes
├── src/tests.rs          16 tests unitaires
├── DESIGN.md             architecture, invariants, limites
├── README.md
└── .gitignore
```

Le manifeste porte `api = "0.2"`, `side = "both"`,
`capabilities = ["registries"]` et le bloc `[native]` ci-dessus. Il ne répète
pas `namespaces = ["cogtopiaquests"]` : avec `id = "cogtopiaquests"`,
`cargo-horizon-mod` refuse la répétition. Le namespace effectif reste
`cogtopiaquests`.

Le paquet final contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, `src/tests.rs` et `uses.json`. `DESIGN.md` et
`.gitignore` ne sont pas embarqués par l'outil.

## 4. Modèle de données

Clé déclarée une fois :

```rust
static QUESTS: AttachmentType<QuestsState> = AttachmentType {
    namespace: "cogtopiaquests",
    name: "quests",
    default: QuestsState::empty,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: true,
    sync: false,
};
```

`copy_on_death = true` : la progression survit au respawn, comme les choix de
recettes de `polymorph`. `sync = false` : P0 n'a pas de client à alimenter.
Chaque joueur a son propre holder `Holder::Player(uuid)` ; aucun état de niveau
n'est lu ni écrit.

```rust
pub struct QuestsState {
    active: BTreeSet<String>,          // commencées, pas terminées
    completed: BTreeSet<String>,       // terminées
    claimed: BTreeSet<String>,         // terminées et réclamées
    progress: BTreeMap<String, u32>,   // id -> progression, 0..=cible
}
```

Les champs sont privés : seuls `start`, `set_progress`, `complete`, `claim` et
le décodeur écrivent l'état.

### NBT version 1

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `active` | `List<String>` | ids actifs, triés, 0 à 256 |
| `completed` | `List<String>` | ids terminés, triés, 0 à 1024 |
| `claimed` | `List<String>` | sous-ensemble de `completed`, trié |
| `progress` | `Compound<String -> Int>` | id -> progression, 0 à la cible |

`Compound` est un `BTreeMap` et chaque liste est encodée depuis un `BTreeSet` :
l'encodage est trié et déterministe. Les ids acceptés sont ASCII minuscules,
où l'ordre UTF-16 de Java et l'ordre octet coïncident.

### Invariants vérifiés

- Id : 1 à 64 caractères, `[a-z0-9_.-]` uniquement.
- Cible : 1 à 1 000 000 ; `0` est refusé.
- Progression toujours bornée à `0..=cible` ; `/quest progress` ramène les
  valeurs négatives à `0` et plafonne les valeurs trop grandes à la cible.
- `active ∩ completed = ∅` : une quête terminée ne redémarre pas en P0.
- `claimed ⊆ completed` : réclamation impossible sans complétion.
- `progress` contient exactement une entrée par quête active ou terminée.
- Une quête du catalogue terminée a une progression égale à sa cible.
- 256 actives maximum, 1024 terminées maximum (bornes de payload).
- Un payload invalide est signalé (`AttachmentError::Decode`), jamais réparé
  ni remplacé par le défaut ; la commande refuse alors d'écrire.

## 5. Catalogue de quêtes

Aucun fichier n'est lu : le catalogue est la constante `QUEST_TABLE`.

| Id | Titre | Description | Cible | Récompense (texte) |
| --- | --- | --- | ---: | --- |
| `first_steps` | First Steps | Take your first steps in Cogtopia and get your bearings. | 1 | 50 Cogs |
| `team_player` | Team Player | Join a team with /team join \<name\> and meet your neighbours. | 1 | 150 Cogs |
| `power_on` | Power On | Place three Power Grid connectors to start a network. | 3 | 300 Cogs |

`claim` écrit l'id dans `claimed` et affiche le texte de récompense avec la
mention « payout is not implemented yet ». Aucun item n'est créé, aucune
monnaie n'est créditée.

## 6. Commandes et permissions

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/quest list` | 0 | Actives avec progression, terminées (réclamée ou non), disponibles |
| `/quest start <id>` | 0 | Démarre une quête du catalogue, non terminée, non déjà active |
| `/quest progress <id> <n>` | 0 | Fixe la progression d'une quête active, bornée à `0..=cible` |
| `/quest complete <id>` | 0 | Termine une quête active dont la progression atteint la cible |
| `/quest claim <id>` | 0 | Réclame une quête terminée, une seule fois |

Toutes les commandes exigent une source joueur : console, command block,
minecart de command block et fonction sans joueur sont refusés. Aucune commande
n'accepte un autre joueur en cible : on ne peut pas modifier la progression de
quelqu'un d'autre.

`/quest progress` est ouvert au niveau 0 **volontairement** : c'est le point
d'entrée de laboratoire demandé par le workstream. Il ne fonctionne que sur une
quête active et ne peut pas dépasser la cible ; `complete` et `claim` gardent
leurs règles.

Refus explicites (feedback, aucune écriture, aucun panic) :

- source non joueur ;
- id inconnu du catalogue ;
- démarrage en double ou d'une quête terminée ;
- progression sur une quête non commencée ;
- complétion sous la cible (« needs N progress, you have M ») ;
- réclamation avant complétion ou en double ;
- argument manquant ou du mauvais type ;
- payload sauvegardé invalide.

## 7. Tests (16/16)

```
running 16 tests
test tests::claim_requires_completion_and_is_once_only ... ok
test tests::command_tree_registers_five_level_zero_usages ... ok
test tests::complete_requires_the_target ... ok
test tests::commands_refuse_console_unknown_and_out_of_order ... ok
test tests::commands_start_progress_complete_claim ... ok
test tests::default_encodes_the_documented_empty_schema ... ok
test tests::decode_refuses_inconsistent_payloads ... ok
test tests::ids_are_bounded ... ok
test tests::list_shows_active_completed_and_available ... ok
test tests::nbt_round_trip_keeps_every_field ... ok
test tests::progress_command_clamps_negative_and_keeps_the_active_quest ... ok
test tests::progress_is_clamped_to_the_target ... ok
test tests::quest_table_is_consistent ... ok
test tests::start_refuses_duplicates_and_completed_quests ... ok
test tests::the_active_limit_is_enforced ... ok
test tests::two_player_holders_keep_separate_quests ... ok

test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Couverture :

| Test | Ce qu'il prouve |
| --- | --- |
| `default_encodes_the_documented_empty_schema` | schéma vide, types NBT, aller-retour |
| `quest_table_is_consistent` | 3 entrées, ids uniques/valides, cibles non nulles, textes présents |
| `start_refuses_duplicates_and_completed_quests` | démarrage, doublon, redémarrage interdit, id majuscule, cible 0 |
| `progress_is_clamped_to_the_target` | 2/3, 9→3, retour à 0, refus hors quête active puis hors quête terminée |
| `complete_requires_the_target` | refus 0/3, succès à 3/3, refus d'une quête jamais commencée |
| `claim_requires_completion_and_is_once_only` | refus avant complétion, claim unique, refus d'une quête non terminée |
| `nbt_round_trip_keeps_every_field` | actif + terminé + réclamé, progression, ordre trié |
| `decode_refuses_inconsistent_payloads` | version, types, chevauchement, claimed sans completed, progression manquante/hors cible/négative, 257 actives |
| `two_player_holders_keep_separate_quests` | deux joueurs isolés, aucune fuite sur `Holder::Level` |
| `the_active_limit_is_enforced` | 256 acceptées, 257e refusée, slot libéré réutilisable |
| `ids_are_bounded` | vide, 65 caractères, espace, `/`, `:`, cible > 1 000 000 |
| `commands_start_progress_complete_claim` | cycle complet par commandes, relecture de l'attachment, claim double refusé, autre joueur intact |
| `commands_refuse_console_unknown_and_out_of_order` | console, id inconnu, doublon, complétion trop tôt, mauvais type, argument manquant, sous-commande inconnue, aucune écriture |
| `progress_command_clamps_negative_and_keeps_the_active_quest` | `-5` → `0` avec mention « clamped », `3/3` accepté |
| `list_shows_active_completed_and_available` | lignes actives/terminées/disponibles, réclamée et non réclamée |
| `command_tree_registers_five_level_zero_usages` | 5 usages, tous niveau 0 |

`FakeHost` fournit les joueurs et le feedback des commandes. L'isolation entre
joueurs utilise un `PerHolderStore` local (une map par holder), comme
`polymorph` et `cogtopiaclaims` : le `FakeHost` répond volontairement tous les
holders depuis une map unique, ce qui ne peut pas prouver l'isolation.

Le code de production n'utilise ni `unwrap`, ni `expect`, ni `panic!` : seuls
`unwrap_or` et `unwrap_or_default` apparaissent, et ils ne paniquent pas.

## 8. Validation

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 37.40s
Cogtopia Quests uses 170 items of the API (2 Part kinds, 1 capability, 44 fields
or variants, 4 hooks, 7 hook arguments, 1 macro, 53 methods, 11 traits, 47
types). Made for 0b14f8a.
```

L'outil signale quatre constructions champ par champ (`AttachmentCodec`,
`AttachmentType`, `RegisterCommandsEvent`, `RunModCommandEvent`) : une addition
de champ dans un futur build cassera ces lignes, ce qui est attendu.

### `cargo test`

16 tests, 0 échec, 0 ignoré (sortie complète ci-dessus).

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/cogtopiaquests.hmod
```

### `cargo horizon-mod check target/horizon-mod/cogtopiaquests.hmod`

```
cogtopiaquests 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  24143 bytes, SHA-256 f5936435e75252757cc96ea3a69f6e02f8cb3c628aede290d1db7f5dd24c437d, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

## 9. Paquet final

| Élément | Valeur |
| --- | --- |
| Taille | **24 143 octets** |
| SHA-256 | `f5936435e75252757cc96ea3a69f6e02f8cb3c628aede290d1db7f5dd24c437d` |
| Contenu | `horizon-mod.toml` (806 o), `Cargo.toml` (717 o), `Cargo.lock` (8 839 o), `README.md` (8 590 o), `src/lib.rs` (26 537 o), `src/tests.rs` (24 682 o), `uses.json` (24 295 o) |
| Signature | non signé (`unsigned`) |

Le paquet est construit depuis l'arborescence livrée du Vault (README inclus)
par `/work/cogtopiaquests-final2`. Deux builds successifs de cette même
arborescence donnent la même taille et le même SHA.

## 10. Ce qui manque

### GUI

Aucune. Le SDK `0b14f8a` n'expose pas d'API de livre ou d'écran de quêtes, et
P0 n'a pas de client Horizon à alimenter. `/quest list` est le seul rendu. Une
GUI future lira le même `QuestsState` sans changer le codec.

### Convertisseur de données FTB Quests

Aucun. Aucun format FTB (snbt, chapitres, récompenses) n'est lu, aucun asset
n'est importé, aucun code n'est repris. Le catalogue est la constante Rust
`QUEST_TABLE`. Un convertisseur clean-room reste un workstream séparé.

### Récompense réelle

`claim` enregistre la réclamation (idempotente par construction : un second
claim est refusé) et affiche le texte. Aucun item, aucune monnaie. Le jour où
une API de paiement ou d'item existera, `claimed` servira de journal
d'idempotence.

### Hooks de gameplay

`first_steps`, `team_player` et `power_on` ne se valident pas automatiquement :
poser un bloc, rejoindre une équipe ou placer un connecteur ne touche pas
`progress`. Les commandes sont le seul chemin en P0. Il manque un hook
annulable « poser/utiliser un bloc » côté SDK, et un événement d'équipe
inter-mods (les attachments de `cogtopiateams` sont privés).

## 11. Limites honnêtes

- Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La
  sortie exacte en jeu, la persistance après redémarrage et le comportement
  multi-joueurs n'ont **pas** été exercés dans un monde réel.
  `cargo horizon-mod check` valide le paquet et ses ids, pas le chargement.
- `QuestsState` accepte des ids valides hors catalogue (le décodeur ne les
  rejette pas, pour ne jamais perdre une sauvegarde). Les commandes, elles,
  refusent tout id absent de `QUEST_TABLE` ; `list` affiche « unknown quest »
  pour un id orphelin actif ou terminé.
- La limite de 256 actives n'est atteignable que par l'API d'état (le
  catalogue P0 n'a que 3 quêtes) ; elle est testée avec des ids synthétiques.
- `mods/queue.json` laisse l'item `ftbquests` en `in_progress`, et
  `mods/README.md` / `mods/QUEUE.md` ne listent pas encore ce projet : ces
  fichiers d'orchestration n'ont pas été modifiés par ce workstream.

## 12. Prochaines étapes

1. Brancher les hooks de gameplay quand ils existeront, en réutilisant
   `set_progress`/`complete` avec la cible du catalogue.
2. Ajouter le paiement réel de la récompense derrière `claim`, avec `claimed`
   comme clé d'idempotence.
3. Écrire le convertisseur FTB Quests en clean-room, hors de ce crate.
4. Ajouter la GUI quand une API d'écran sera disponible.
5. Valider en jeu : démarrage, progression, complétion, claim, redémarrage,
   deux joueurs, console refusée.
