# `mod/cogtopiascripts` — les 16 scripts KubeJS, sans Rhino (P0)

Projet natif Horizon du workstream **Cogtopia Scripts P0**. Il remplace la
dépendance KubeJS du pack par :

- un **inventaire compilé** des 16 scripts (`.js`, 1 036 lignes), avec un
  verdict par script et la raison ;
- **deux fichiers de tags** en data pure ;
- **deux règles natives** serveur, avec refus explicites.

Aucun code KubeJS, aucun JavaScript, aucun runtime Rhino, aucun asset recopié.
La commande `/cogtopiascripts status` imprime le tableau ; elle ne prétend pas
qu'une règle a été exercée en jeu.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Inventaire des 16 scripts + `/cogtopiascripts status` | **livré** | table compilée, testée |
| `minecraft:enderman_holdable` vidé | **livré (data)** | `data/minecraft/tags/block/enderman_holdable.json` |
| `minecraft:moss_block` retiré de `minecraft:dirt` | **livré (data)** | `data/minecraft/tags/item/dirt.json` (`remove`) |
| `stop_endermen` — garde anti-grief des endermen | **livré (natif)** | `entity_mob_griefing` |
| `light_fix` — relight de `minecraft:light` | **livré (natif)** | `entity_place` + `break_block` → `LevelRef::check_light` |
| `light_fix` — `destroySpeed = 0`, `requiresTool = false` | **refusé** | le SDK ne surcharge les propriétés que des blocs déclarés par le mod |
| `light_drop`, `light_swap` | **bloqué** | composants `block_state`/`custom_name`, `#c:glass_blocks` vide, budget natif P0 |
| Recettes Create (`json_recipes`, `recipes_add`, `simplemagnet_recipe`) | **bloqué** | types `create:*` et items `create:*` / `railways:*` absents |
| `simplemagnet` (item, comportement) | **bloqué** | item absent, tick joueur + motion d'entités |
| `justcreatepop` (15 blocs, loot, tooltips) | **bloqué** | contenu P1 : blocs, modèles, textures, LootJS |
| `create_wrench` | **bloqué** | namespace `create`, mods Create/Deco/DnDesor absents |
| `recipes_remove`, `modid_change` | **abandonné** | mods cibles absents, aucun effet restant |

Total : **3 scripts portés** (2 data, 1 natif), **2 abandonnés**,
**11 bloqués**. Le détail par script est dans
`reports/workstreams/cogtopiascripts-p0.md`.

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust épinglée par le SDK | 1.99.1 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK est extrait dans `.horizon/sdk/` par la première commande
`cargo horizon-mod` ; il n'est jamais versionné dans le Vault.

## Arborescence

```
mods/cogtopiascripts/
├── horizon-mod.toml          id = cogtopiascripts, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                table des verdicts, règles natives, commande
├── src/tests.rs              16 tests (table, commande, refus, data)
├── data/minecraft/tags/block/enderman_holdable.json
├── data/minecraft/tags/item/dirt.json
└── README.md
```

Les deux fichiers sont sous `data/minecraft/tags/` : la clôture de contenu
d'Horizon autorise tout mod à ajouter aux tags vanilla et `c`, et seulement
là pour un namespace qui n'est pas le sien. Le chargeur de tags applique
`values` puis `remove`, et `replace` coupe les couches inférieures.

## Règles natives

### `stop_endermen` — `entity_mob_griefing`

Le script vidait `minecraft:enderman_holdable`, ce qui empêche un enderman de
**prendre** un bloc. La garde native refuse le `entity_mob_griefing` de
`minecraft:enderman` : prise **et** pose du bloc déjà porté. Refus explicites :

- tout autre type (`minecraft:endermite`, `minecraft:zombie`, `minecraft:shulker`,
  `minecraft:player`, chaîne vide) n'est pas touché ;
- un handle d'entité périmé ou sans type lisible n'est pas touché ;
- le spawn, la téléportation, la colère et les attaques ne sont **pas**
  annulés : ce ne sont pas des actions de grief, et le script d'origine ne les
  touchait pas.

### `light_fix` — `check_light`

Le script d'origine modifiait `minecraft:light` (`destroySpeed = 0`,
`requiresTool = false`). Le SDK n'expose cette surcharge que pour les blocs
qu'un mod déclare ; le port garde donc la partie « lumière » :

- `entity_place` : après la pose d'un `minecraft:light`, `LevelRef::check_light`
  est mise en file pour la prochaine mise à jour de lumière ;
- `break_block` : même chose à la casse, la vérification étant appliquée après
  le retrait du bloc.

Refus explicites : tout autre bloc, une pose sans `placer`, un `placer` sans
niveau, une casse sans joueur agissant, et un `check_light` qui répond `false`
(niveau périmé, chunk non chargé, hors hauteur, client). Aucun `destroySpeed`
n'est modifié.

## Commandes

```
/cogtopiascripts status     tableau des 16 scripts + compteurs
/cogtopiascripts            ligne d'usage
```

`status` est ouvert au niveau 0 : la commande ne lit que la table compilée et
n'écrit rien. Toute autre commande rend `Flow::Continue`.

## Tests

```sh
cargo test
```

16 tests couvrent : les 16 lignes uniques, les compteurs (2 data, 1 natif,
2 abandonnés, 11 bloqués), les livraisons nommées, l'en-tête et les 16 lignes
de `status`, l'usage, les trois formes de sous-commande refusées, le
`Flow::Continue` d'une autre commande, l'accès niveau 0, les décisions et les
libellés de refus des deux règles, et le JSON des deux tags.

## Limites

- Aucun client ni serveur Horizon n'a été lancé sur CT 152 : les règles sont
  prouvées au niveau API, tests et paquet, pas en jeu.
- `cargo horizon-mod check` sur un paquet ne résout pas les identifiants de
  data (limite du packer documentée par le spike SDK) ; les tests locaux
  vérifient la structure et le JSON, pas le chargement en jeu.
- Les 11 scripts bloqués dépendent de mods non portés (Create, Create Deco,
  DnDesor, Railways, Create SA, Easy Villagers, Sophisticated Backpacks, LootJS,
  justcreatepop, simplemagnet) ; ils ne peuvent pas être « portés » sans ces
  items et ces types de recettes.
