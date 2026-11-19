# Workstream Cogtopia Claims P0 — registre de chunks persistant

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/cogtopiaclaims-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucune protection de bloc,
aucune GUI, aucune carte, aucun code ni asset FTB.**

## 1. Résumé

`mods/cogtopiaclaims` remplace la partie **registre de claims** de FTB Chunks
par un projet natif Horizon propre. Il compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un attachment `cogtopiaclaims:claims` sur `Holder::Level`, avec codec NBT
  versionné et validé ;
- une map déterministe `dimension:x:z -> Claim` (owner UUID, nom, équipe,
  date de création, libellé) bornée à 1024 claims ;
- les commandes serveur `/claim here|unclaim|info|list|transfer` (niveau 0) et
  `/claim admin unclaim <x> <z>` (niveau 2) ;
- 17 tests unitaires, dont 8 passent par `mod_api::testing::FakeHost`.

Il ne contient **pas** de hook de casse/pose de bloc, d'usage de bloc,
d'explosion, de GUI, de carte ni d'import FTB. Le README et ce rapport le
disent sans ambiguïté : c'est un registre de propriété, pas encore un système
de protection.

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

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers
`/work/cogtopiaclaims-p0/.horizon/sdk` pour l'itération, puis vers
`/work/cogtopiaclaims-final/.horizon/sdk` pour le paquet final construit depuis
l'arborescence livrée. Le Vault ne contient ni `.horizon`, ni `target`, ni
`.hmod`.

## 3. Arborescence livrée

```
mods/cogtopiaclaims/
├── horizon-mod.toml      id = cogtopiaclaims, version = 0.1.0, side = both
├── Cargo.toml
├── src/lib.rs            attachment, NBT, parsing des clés, commandes
├── src/tests.rs          17 tests unitaires
├── DESIGN.md             architecture, invariants, blocages amont
├── README.md
└── .gitignore
```

Le manifeste porte `capabilities = ["registries"]`, `api = "0.2"`,
`side = "both"` et le bloc `[native]` ci-dessus. Il ne répète pas
`namespaces = ["cogtopiaclaims"]` : avec `id = "cogtopiaclaims"`,
`cargo-horizon-mod` refuse la répétition (`namespace ... is listed twice`).
Le namespace effectif reste `cogtopiaclaims`.

Le paquet final contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, `src/tests.rs` et `uses.json`. `DESIGN.md` et
`.gitignore` ne sont pas embarqués par l'outil.

## 4. Modèle de données

Clé déclarée une fois :

```rust
static CLAIMS: AttachmentType<ClaimsState> = AttachmentType {
    namespace: "cogtopiaclaims",
    name: "claims",
    default: ClaimsState::empty,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};
```

Schéma `version = 1`, sauvegardé par le moteur avec le niveau dans
`horizon:attachments` :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `claims` | `Compound` | `dimension:x:z` -> enregistrement de claim |

Un enregistrement de claim :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `owner_uuid` | `String` | UUID canonique `8-4-4-4-12` du propriétaire |
| `owner_name` | `String` | nom de compte au moment du claim |
| `team_name` | `String` | instantané d'équipe, vide pour un claim personnel |
| `created_at` | `Long` | game time du niveau à la création, >= 0 |
| `name` | `String` | libellé optionnel, vide si absent |

Bornes et invariants :

- **1024 claims max par niveau** (payload borné, messages lisibles) ;
- **un chunk = un claim** : la deuxième prise est refusée en nommant l'owner
  existant, sans aucune écriture ;
- clé **canonique** `dimension:x:z` : dimension `namespace:path` minuscule
  valide, coordonnées décimales sans `+`, sans zéro de tête, sans `-0`, dans
  `-1 875 000..=1 875 000` chunks (bordure vanilla de 30 M de blocs) ;
- UUID canonique obligatoire, nom de joueur 1..=16 `[A-Za-z0-9_]`, nom
  d'équipe 0..=32 `[A-Za-z0-9_-.+]`, libellé 0..=32 `[A-Za-z0-9_-.+]` ;
- `copy_on_death = false`, `sync = false` : ce n'est pas une donnée de joueur
  et le P0 n'a pas de client à alimenter ;
- **aucune suppression à la déconnexion** : le mod n'implémente pas
  `player_logged_out` et ne touche jamais aux attachments de joueur ;
- un payload invalide est signalé (`AttachmentError::Decode`), jamais réparé ni
  remplacé par le défaut ; les commandes refusent alors d'écrire ;
- `Compound` est un `BTreeMap` : l'encodage est trié par ordre UTF-16 de Java.
  Les clés, UUID, noms et libellés acceptés sont ASCII, où l'ordre UTF-16 et
  l'ordre octet coïncident. L'ordre est donc déterministe.

### Parsing de clé

La dimension contient elle-même un `:` (`minecraft:the_nether`), donc
`ChunkKey::parse` découpe les deux coordonnées **par la droite**
(`rsplitn(3, ':')`). Une clé relue doit se réécrire à l'identique
(`key.to_string() == texte`) : `01`, `-0`, `+1`, `Minecraft:…`, une dimension
absente ou une coordonnée hors bordure sont refusés.

### Portée par niveau

`Holder::Level` est le niveau **en place** pour le hook ; le SDK n'expose pas
de holder serveur global. Chaque dimension garde donc sa propre map bornée,
mais chaque clé porte sa dimension. Une commande de joueur utilise la dimension
du joueur ; une commande console utilise la dimension d'exécution. Le cas
`/execute in` d'un joueur est documenté comme non supporté en P0.

### Équipes

`team_name` est persisté, validé et déjà appliqué par la règle de retrait
(`Claim::can_manage` : propriétaire **ou** membre de l'équipe du claim). Mais
aucune commande ne le remplit : `cogtopiateams` garde ses équipes dans un
`AttachmentType` privé sur le même holder, et le SDK n'offre aucun accès typé
inter-mods. Tout claim créé par `/claim here` est donc personnel
(`team_name = ""`) tant qu'un registre d'équipes partagé n'existe pas. Aucune
permission n'est déduite d'un nom d'équipe fourni par le joueur.

## 5. Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/claim here [<name>]` | 0 | Revendique le chunk de la position d'exécution |
| `/claim unclaim` | 0 | Libère ce chunk (propriétaire ou équipe) |
| `/claim info` | 0 | Décrit le chunk de la position d'exécution |
| `/claim info <x> <z>` | 0 | Décrit le chunk `(x, z)` de la dimension d'exécution |
| `/claim list` | 0 | Liste les claims du joueur, dans l'ordre des clés |
| `/claim transfer <player>` | 0 | Transfère ce chunk à un joueur en ligne (propriétaire seul) |
| `/claim admin unclaim <x> <z>` | 2 | Retire n'importe quel claim de la dimension d'exécution |

Refus explicites, avec feedback et sans panic :

- console, command block, minecart de command block ou fonction sans joueur :
  « run this as a player; claims belong to players » ;
- chunk déjà pris : « … is already claimed by Alice (uuid) » ;
- retrait par un non-propriétaire : « … belongs to Alice (uuid), not to you » ;
- transfert par un non-propriétaire, vers soi-même, ou chunk non claimé ;
- coordonnées hors bordure, clé non canonique, argument manquant ou du mauvais
  type ;
- `/claim admin …` sous le niveau 2 : « needs permission level 2 » ;
- payload sauvegardé invalide : « cannot read the saved claims: … ».

## 6. Permissions

| Acteur | Peut | Ne peut pas |
| --- | --- | --- |
| Joueur niveau 0 | `here`, `info`, `list`, `unclaim` et `transfer` de **ses** claims | retirer ou transférer le claim d'un autre ; `admin` |
| Membre d'équipe du claim | `unclaim` du claim de son équipe (règle prête, team vide en P0) | `transfer` (propriétaire seul) |
| Opérateur niveau 2 | `admin unclaim <x> <z>` sur n'importe quel claim | contourner la validation de clé |
| Console / command block | `info <x> <z>`, `admin unclaim` | toute commande qui exige une identité joueur |

La vérification est double pour `admin` : l'arbre de commandes exige le niveau
2, et le handler revérifie `event.source.permission() >= Gamemasters` avant
d'écrire. Un appel direct sous le niveau 0 est refusé et testé.

## 7. Tests (17/17)

```
running 17 tests
test tests::chunk_key_parses_and_formats_canonical_text ... ok
test tests::chunk_key_refuses_invalid_text ... ok
test tests::admin_unclaim_requires_level_two_and_removes_any_claim ... ok
test tests::claims_of_filters_owner_and_team_in_key_order ... ok
test tests::command_claim_info_and_unclaim_cycle ... ok
test tests::command_refuses_a_taken_chunk_and_another_owners_unclaim ... ok
test tests::command_refuses_console_for_player_only_usages ... ok
test tests::command_list_shows_own_claims_in_key_order ... ok
test tests::command_transfer_moves_the_claim_to_an_online_player ... ok
test tests::claim_records_owner_and_refuses_a_duplicate ... ok
test tests::command_tree_registers_level_zero_and_level_two ... ok
test tests::nbt_round_trip_keeps_every_field_and_order ... ok
test tests::shared_empty_state_is_not_written_by_a_read ... ok
test tests::transfer_is_owner_only_and_refuses_self ... ok
test tests::unclaim_requires_the_owner_or_the_same_team ... ok
test tests::claim_limit_is_enforced ... ok
test tests::decode_refuses_invalid_payloads ... ok

test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Couverture :

| Test | Ce qu'il prouve |
| --- | --- |
| `chunk_key_parses_and_formats_canonical_text` | dimension namespacée avec `/`, coordonnées négatives, `from_block`, bordure exacte |
| `chunk_key_refuses_invalid_text` | clé vide/incomplète, majuscule, espace, `+1`, `01`, `-0`, hors bordure, débordement |
| `claim_records_owner_and_refuses_a_duplicate` | champs du claim, doublon refusé sans écriture, UUID/nom/équipe/libellé invalides |
| `unclaim_requires_the_owner_or_the_same_team` | propriétaire, équipe (casse ignorée), tiers, claim personnel, double retrait |
| `claim_limit_is_enforced` | 1024 claims acceptés, 1025e refusé, état inchangé |
| `nbt_round_trip_keeps_every_field_and_order` | 3 claims, tous les champs, ordre trié du compound, encodage déterministe |
| `decode_refuses_invalid_payloads` | version, types, clé invalide, 6 enregistrements invalides, 1025 entrées |
| `claims_of_filters_owner_and_team_in_key_order` | filtre propriétaire/équipe, dédoublonnage, ordre |
| `transfer_is_owner_only_and_refuses_self` | non-propriétaire, soi-même, chunk non claimé, conservation date/libellé |
| `command_claim_info_and_unclaim_cycle` | cycle complet par commandes, feedback, attachment relu |
| `command_refuses_console_for_player_only_usages` | 4 usages joueur refusés en console, aucune écriture |
| `command_refuses_a_taken_chunk_and_another_owners_unclaim` | doublon et retrait par un tiers via commandes |
| `command_list_shows_own_claims_in_key_order` | 2 claims d'Alice listés dans l'ordre, claim de Bob exclu |
| `command_transfer_moves_the_claim_to_an_online_player` | transfert par commande puis retrait par le nouveau propriétaire |
| `admin_unclaim_requires_level_two_and_removes_any_claim` | refus niveau 0, succès niveau 2, sous-commande inconnue |
| `command_tree_registers_level_zero_and_level_two` | 7 usages niveau 0 + 1 usage niveau 2, total 8 |
| `shared_empty_state_is_not_written_by_a_read` | lecture sans insertion du défaut, codec présent, politiques `false` |

`FakeHost` n'a ni position de joueur ni lecture de nom de dimension pendant la
phase `Packages` (phase des tests unitaires). Deux coutures `#[cfg(test)]`
existent : une horloge réglable pour `created_at`, et une dimension réglable
pour la **seule branche console**. La branche joueur teste le vrai
`PlayerRef::dimension`, et les coordonnées viennent de
`CommandInvocation::position`, résolu par le dispatcher. Le chemin de
production (`LevelRef::game_time`, `DimensionKey::id`) est compilé par
`cargo horizon-mod check`, qui n'active pas `cfg(test)`.

## 8. Validation

### `cargo horizon-mod check`

```
Cogtopia Claims uses 183 items of the API (1 Part kind, 1 capability, 45 fields
or variants, 1 function, 3 hooks, 6 hook arguments, 1 macro, 68 methods,
15 traits, 42 types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
quatre constructions champ par champ (`AttachmentCodec`, `AttachmentType`,
`RegisterCommandsEvent`, `RunModCommandEvent`) : une addition de champ dans un
futur build cassera ces lignes, ce qui est attendu.

### `cargo test`

17 tests, 0 échec, 0 ignoré (sortie complète ci-dessus).

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/cogtopiaclaims.hmod
```

### `cargo horizon-mod check target/horizon-mod/cogtopiaclaims.hmod`

```
cogtopiaclaims 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  29661 bytes, SHA-256 9af080fd0ae7a25ea30f1958ed912c5bdc2a304127ab2ac233b41b05110f2c47, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

### Paquet final

| Élément | Valeur |
| --- | --- |
| Taille | **29 661 octets** |
| SHA-256 | `9af080fd0ae7a25ea30f1958ed912c5bdc2a304127ab2ac233b41b05110f2c47` |
| Contenu | `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `src/lib.rs`, `src/tests.rs`, `uses.json` |
| Signature | non signé (`unsigned`) |

Le paquet est construit **depuis l'arborescence livrée** (celle du Vault, README inclus)
par `/work/cogtopiaclaims-final2`. Le build est reproductible : deux builds successifs
de cette même arborescence donnent la même taille et le même SHA.

## 9. Manque d'API pour l'application (protection)

Le registre est en place, mais rien n'empêche encore de casser un bloc dans un
claim. Constat sur le SDK `0b14f8a` :

1. **Aucun hook annulable de casse de bloc.** Il n'existe pas d'événement
   `block_break` / `block_place` qui donne le joueur, la dimension et la
   position **avant** que le bloc change. Sans lui, un claim ne peut pas
   refuser l'action.
2. **Aucun hook d'utilisation de bloc.** Coffres, fourneaux, portes, lits,
   seaux et tables de craft ne peuvent pas être filtrés par claim.
3. **Aucun filtre d'explosion par bloc.** Une explosion qui touche un claim ne
   peut pas être limitée aux blocs hors claim.
4. **Aucun accès partagé aux attachments d'un autre mod.** Le pont
   `cogtopiateams` -> `claims` demanderait un registre d'équipes commun ou une
   lecture typée inter-mods ; ni l'un ni l'autre n'est exposé. Déclarer une
   seconde `AttachmentType` sur `cogtopiateams:teams` avec un autre type
   produirait un `TypeMismatch` ou un doublon de codec.

Demande amont à ouvrir : `mod API: cancellable block break/place hook with
player, dimension and position`, puis `block use` et `explosion block filter`.
Tant que ces hooks n'existent pas, `cogtopiaclaims` est un **registre de
propriété honnête**, pas un remplacement de FTB Chunks.

## 10. Limites honnêtes

- Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La
  sortie exacte en jeu de `/claim`, la persistance après redémarrage et le
  comportement multi-dimension n'ont **pas** été exercés dans un monde réel.
  `cargo horizon-mod check` valide le paquet et ses ids, pas le chargement en
  jeu.
- La branche équipe de `unclaim` est testée au niveau de `ClaimsState` mais
  n'est pas atteignable en jeu tant que le pont `cogtopiateams` manque.
- Le cas `/execute in` d'un joueur n'est pas supporté : la clé suit la
  dimension du joueur, le niveau en place peut suivre la dimension d'exécution.
  Les commandes normales et la console sont cohérentes.
- `mods/queue.json` laisse l'item `ftbchunks` en `in_progress` et
  `mods/README.md` / `mods/QUEUE.md` ne listent pas encore ce projet : ces
  fichiers d'orchestration n'ont pas été modifiés par ce workstream.

## 11. Prochaines étapes

1. Ouvrir la demande amont `block break/place` avec ce registre comme repro
   minimal.
2. Quand le hook existe, lire `cogtopiaclaims:claims` dans l'événement et
   annuler les actions d'un non-propriétaire, sans charger de chunk.
3. Exposer un registre d'équipes partagé (ou une lecture inter-mods) puis
   remplir `team_name` à la création du claim.
4. Valider en jeu : claim, redémarrage, deux dimensions, deux joueurs, console,
   `/claim admin unclaim`.
