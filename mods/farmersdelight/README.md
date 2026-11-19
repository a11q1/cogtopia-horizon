# `mods/farmersdelight` — marmite persistante (P0)

Première brique réelle du port Farmer's Delight : un bloc
`farmersdelight:cooking_pot`, un block entity natif persistant, un inventaire de
six emplacements, un drapeau de chaleur, un minuteur de cuisson et quatre
commandes serveur.

Le P0 est **un minuteur, pas une recette** : aucun matching de recette, aucune
consommation d'ingrédient, aucun résultat produit, aucun aliment, aucune culture,
aucune planche à découper, aucun effet et aucun rendu.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `farmersdelight:cooking_pot` | **livré** | bloc data sur template `minecraft:iron_block` |
| Block entity `farmersdelight:cooking_pot` | **livré** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v1 validé | **livré** | `version`, `items`, `cooking_time`, `total_time`, `heat`, `recipe_id`, `name` |
| Inventaire 6 emplacements | **livré** | liste NBT validée, insertion dans le premier slot libre |
| Tick serveur | **livré** | initialisation au premier tick, puis avance du minuteur |
| Publication client | **livrée** | `block_entity_update_tag`, aucun renderer |
| `/cookingpot info [<x> <y> <z>]` | **livrée** | niveau 0, lecture seule |
| `/cookingpot insert <item> <count>` | **livrée** | niveau 2, sous les pieds |
| `/cookingpot heat <0..1>` | **livrée** | niveau 2, sous les pieds |
| `/cookingpot start <recipe_id> <total_ticks>` | **livrée** | niveau 2, total borné à `1..=1200` |
| Recettes, consommation, résultat | **hors P0** | phase suivante |
| Aliments, cultures, planche à découper | **hors P0** | phases suivantes |
| Effets de nourriture, rendu, interface | **hors P0** | phases suivantes |

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust épinglée par le SDK | 1.99.1 |
| Toolchain du nœud CT 152 | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

## Arborescence

```
mods/farmersdelight/
├── horizon-mod.toml          id = farmersdelight, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, NBT v1, minuteur, commandes, tests
├── data/farmersdelight/horizon/block/cooking_pot.json
├── assets/farmersdelight/blockstates/cooking_pot.json
├── assets/farmersdelight/models/block/cooking_pot.json   (cube_all, texture iron_block)
├── assets/farmersdelight/models/item/cooking_pot.json
├── assets/farmersdelight/lang/en_us.json
├── README.md
└── .gitignore
```

Le bloc copie `minecraft:iron_block` (dureté 5, résistance 6, outil requis,
`map_color` 29) et réutilise `minecraft:block/iron_block` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["farmersdelight:cooking_pot"])` ; le block entity est créé par le
moteur au placement.

## NBT v1

Sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `items` | `List<Compound>` | au plus 6 entrées `{slot:Int 0..5, id:String, count:Int 1..64}` |
| `cooking_time` | `Int` | `0..=1200`, jamais au-dessus de `total_time` |
| `total_time` | `Int` | `0..=1200` ; `0` = aucune recette lancée |
| `heat` | `Float` | fini, `0.0..=1.0` |
| `recipe_id` | `String` | vide ou identifiant valide, 128 caractères max |
| `name` | `String` | vide par défaut, 128 caractères max |

Les slots `0..=4` sont les cinq emplacements d'ingrédients, le slot `5` est
l'emplacement de résultat. Le P0 ne produit jamais de résultat : le slot 5 est
un emplacement de stockage comme les autres jusqu'aux recettes. La condition du
minuteur est la règle P0 littérale : **les six slots doivent être occupés** pour
que `cooking_time` avance.

L'inventaire vit dans ce compound, pas dans le conteneur `Items` du moteur
(`Registrar::block_container`). Le P0 n'a ni menu ni interaction hopper, et une
seule source de vérité garde `/cookingpot info`, le minuteur et le tag client
d'accord. Une phase ultérieure qui veut la capability `ITEMS` devra déplacer les
slots dans `ModBlockEntityFields::items` et garder ce compound pour les
métadonnées.

Le décodage est défensif : version inconnue, champ manquant ou de mauvais type,
plus de six entrées, slot hors `0..=5`, slot dupliqué, id non namespacé, count
hors `1..=64`, chaleur `NaN`/infinie/hors `0..=1`, `cooking_time > total_time`
ou nom trop long produisent un `Err(String)` lisible. Aucun `unwrap`, aucun
indexage non vérifié, aucun panic sur une valeur du monde.

## Cycle de vie et minuteur

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` écrit le marqueur : six slots vides,
   `cooking_time = 0`, `total_time = 0`, `heat = 0.0`, `recipe_id = ""`,
   `name = ""`. Réponse `Changed`.
3. Aux ticks suivants, le payload est décodé et **seul** `cooking_time` peut
   changer. Rien n'est réparé ni réécrit : un NBT invalide est laissé intact et
   `/cookingpot info` rapporte l'erreur exacte.
4. Le minuteur avance d'un tick si et seulement si `heat > 0`, `recipe_id` non
   vide, `total_time > 0`, `cooking_time < total_time` et les six slots sont
   occupés. Il est borné à `total_time` et ne recule jamais.
5. Quand rien ne change, la réponse est `Unchanged` : un pot inactif ne salit pas
   le chunk. Un tick qui avance écrit le payload et répond `Changed`.
6. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine et aucun tick client n'est
   publié.

`start` borne `total_ticks` à `1..=1200` (les valeurs hors bornes sont ramenées,
pas refusées). Changer de `recipe_id` remet `cooking_time` à zéro ; relancer la
même recette conserve la progression, bornée au nouveau total.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/cookingpot info` | 0 | Affiche slots, temps, chaleur et recette sous les pieds |
| `/cookingpot info <x> <y> <z>` | 0 | Idem aux coordonnées, dimension d'exécution (`execute in` respecté) |
| `/cookingpot insert <item> <count>` | 2 | Insère `count` items dans le premier slot libre sous les pieds |
| `/cookingpot heat <0..1>` | 2 | Règle la chaleur sous les pieds |
| `/cookingpot start <recipe_id> <total_ticks>` | 2 | Lance une recette, total borné à `1..=1200` |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. Sans coordonnées, `info` exige un joueur ; console et command blocks
doivent fournir `<x> <y> <z>`. `insert`, `heat` et `start` exigent toujours un
joueur. Les coordonnées sont bornées à `±30_000_000` avant tout accès au monde.

`insert` prend un **id d'item** (`minecraft:carrot`, `farmersdelight:tomato`)
résolu dans le registre du serveur, pas un stack avec composants : le P0 ne
conserve que l'id et le compte dans son NBT. Il refuse, avant toute écriture :
un id inconnu, un compte nul, négatif ou supérieur à `64` (et au
`max_stack_size` réel de l'item), un inventaire plein, un block entity absent ou
d'un autre type, ou un NBT existant invalide. `heat` refuse une valeur non finie
ou hors `0..=1`. `start` refuse un identifiant vide ou invalide et un argument
manquant. Une commande ne pose pas le bloc : il faut d'abord placer un
`farmersdelight:cooking_pot`.

`info` imprime une ligne du type :

```
cooking pot at 10 63 5: heat=0.500 time=12/200 recipe=farmersdelight:cooking/stew name="" slots=[0:minecraft:carrot x2, 1:minecraft:potato x1, 2:empty, 3:empty, 4:empty, 5:empty]
```

## Tests

`cargo test` : **15 tests, 0 échec**. Ils couvrent le round-trip NBT, l'insertion
et ses refus, l'avance du minuteur et ses blocages (chaleur, recette, total,
slot vide, plafond), le clamp de `start`, la remise à zéro lors d'un changement
de recette, le premier tick et les ticks suivants, le NBT invalide laissé
intact, le tag de mise à jour, les schémas malformés, le parsing des commandes
et les refus console/block entity étranger via `FakeHost`.

Le `FakeHost` du SDK ne fournit pas de stockage NBT de block entity
(`block_entity_data`/`replace_data`) : le chemin succès de `info`, `insert`,
`heat` et `start` n'est donc pas couvert par un faux monde. Le codec, le tick,
la publication et les refus le sont ; `replace_data` réel ne l'est qu'au niveau
API. C'est une limite du double de test, pas du mod.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/farmersdelight-p0`, SDK repris de `/work/powergrid-p0` et jamais poussé
dans le Vault.

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/farmersdelight.hmod
```

Les sorties exactes, la taille et le SHA-256 du paquet sont dans
`reports/workstreams/farmersdelight-p0.md`. Le README est lui-même embarqué dans
le paquet, donc y inscrire son propre digest créerait une référence circulaire.

## Limites

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/cookingpot`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de matching de recette** : `recipe_id` est une chaîne libre validée, pas
  une entrée de registre de recettes. Aucun ingrédient n'est consommé et aucun
  résultat n'est produit.
- **Pas de composants d'item** : `insert` ne conserve que l'id et le compte ; un
  item avec un patch de composants (enchantement, durabilité, nom custom) perd
  ce patch dans le NBT du P0.
- **Pas de conteneur du moteur** : les slots ne sont pas exposés par la
  capability `ITEMS` ; hoppers, comparateurs et menus ne les voient pas.
- **Pas de synchronisation tick par tick** : `block_entity_update_tag` n'est
  appelé qu'à l'envoi du chunk ou au changement de bloc ; rien ne dessine la
  progression.
- **Chunk sali pendant la cuisson** : `cooking_time` change à chaque tick, donc
  la réponse est `Changed` tant que le minuteur avance.
- **Bornes P0 arbitraires** : 1200 ticks (60 s) et 128 caractères sont des
  garde-fous de persistance, pas une spécification de parité Farmer's Delight.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## Namespace

Le manifeste utilise `id = "farmersdelight"` et **ne répète pas**
`namespaces = ["farmersdelight"]` : `cargo-horizon-mod` refuse la répétition
(`namespace farmersdelight is listed twice`), car l'id possède déjà son
namespace. Tous les ids (`farmersdelight:cooking_pot`, type et bloc) restent dans
ce namespace.
