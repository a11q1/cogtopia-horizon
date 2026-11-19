# `mods/gravestone` — tombe persistante (P0)

Première brique réelle du port Gravestone : un bloc `gravestone:grave`, un
block entity natif persistant qui capture l'inventaire et l'XP d'un joueur à sa
mort, et quatre commandes serveur pour lire, restaurer, supprimer et dater la
tombe.

Le P0 s'arrête là : **aucun rendu custom, aucun modèle de tombe, aucun slot
Curios ou sac à dos, aucune base de données**. Le bloc est un cube
`minecraft:stone_bricks` générique, sans renderer ni blockstate propriétaire.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `gravestone:grave` | **livré** | bloc data sur template `minecraft:stone_bricks` |
| Block entity `gravestone:grave` | **livré** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v1 validé | **livré** | `version`, `owner_uuid`, `owner_name`, `items`, `xp`, `created_at`, `expires_at`, `protected`, `name` |
| Capture à la mort | **livrée au niveau SDK** | `player_died` → snapshot → placement → écriture → vidage transactionnel |
| Inventaire 41 slots | **livré** | slots vanilla 0..40, stacks avec composants |
| XP | **livré, avec une limite SDK** | total stocké ; niveau/barre restaurés ; `totalExperience` n'a pas de setter |
| `/gravestone info [<x> <y> <z>]` | **livrée** | niveau 0, lecture seule |
| `/gravestone restore [<x> <y> <z>]` | **livrée** | niveau 2, donne items + XP au joueur qui exécute |
| `/gravestone remove [<x> <y> <z>]` | **livrée** | niveau 2, supprime le bloc |
| `/gravestone expire <ticks>` | **livrée** | niveau 2, TTL sous les pieds |
| Rendu, modèle de tombe | **hors P0** | cube générique seulement |
| Curios, sacs à dos | **hors P0** | dépendances absentes |
| Base de données | **hors P0** | le NBT du chunk est la seule source de vérité |
| Validation en jeu | **non faite** | CT 152 n'a ni client Horizon ni `horizon-launcher` |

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
mods/gravestone/
├── horizon-mod.toml          id = gravestone, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                Part, hook de mort, commandes, tick, tag client, tests
├── src/grave.rs              NBT v1, validation, courbe d'XP, TTL, résumé
├── src/capture.rs            snapshot, choix de position, placement, vidage
├── src/test_support.rs       fixtures d'items résolus pour les tests
├── data/gravestone/horizon/block/grave.json
├── assets/gravestone/blockstates/grave.json
├── assets/gravestone/models/block/grave.json   (cube_all, texture stone_bricks)
├── assets/gravestone/models/item/grave.json
├── assets/gravestone/lang/en_us.json
├── README.md
└── .gitignore
```

Le bloc copie `minecraft:stone_bricks` (dureté 1,5, résistance 6, outil requis,
`map_color` 11) et réutilise `minecraft:block/stone_bricks` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["gravestone:grave"])` ; le moteur crée le block entity au placement.

## NBT v1

Sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `owner_uuid` | `String` | UUID canonique du joueur mort |
| `owner_name` | `String` | nom au moment de la mort, 64 caractères max |
| `items` | `List<Compound>` | au plus 41 entrées `{slot:Int 0..40, item:Compound}` |
| `xp` | `Int` | total de points d'expérience, `0..=i32::MAX` |
| `created_at` | `Long` | game time de la mort, `0..` |
| `expires_at` | `Long` | game time d'expiration ; `0` = jamais |
| `protected` | `Byte` | `1` désactive l'expiration quel que soit `expires_at` |
| `name` | `String` | libellé de la tombe, 128 caractères max |

`items` est **creux** : le numéro de slot est explicite, donc une tombe avec
deux stacks n'écrit pas 41 compounds vides. Les 41 slots sont ceux de
l'inventaire vanilla : 0 à 35 principal, 36 pieds, 37 jambes, 38 torse, 39 tête,
40 main secondaire. Chaque `item` est l'échappement NBT de `ItemStack` (`id`,
`count`, `components` optionnel), donc un objet endommagé ou enchanté garde son
patch de composants. La tombe ne résout pas les ids à la lecture de forme : le
tick et le tag client n'ont pas de host. `resolve_items` fait la résolution au
moment de la restauration et refuse tout le lot si un id est inconnu.

Le décodage est défensif : version inconnue, champ manquant ou de mauvais type,
plus de 41 entrées, slot hors `0..=40`, slot dupliqué, item vide, id non
namespacé, count hors `1..=99`, composants non-compound, UUID non canonique,
`xp` négatif, `expires_at` antérieur à `created_at`, `protected` hors 0/1 ou nom
trop long produisent un `Err(String)` lisible. Aucun `unwrap`, aucun indexage
non vérifié, aucun panic sur une valeur du monde.

### Premier tick, ticks suivants, tag client

- Un compound vide reçoit au **premier tick** un marqueur valide : UUID zéro,
  aucun item, `xp = 0`, `created_at = 0`, `expires_at = 0`, `protected = 1`,
  `name = ""`. Réponse `Changed`.
- Aux ticks suivants, le payload est laissé intact. La seule écriture possible
  est l'expiration : si `expires_at > 0` et `protected = 0`, le tick prend le
  niveau « in place » (`host.levels().list_levels()` + `LevelRef::in_place`),
  lit `game_time`, et retire le bloc si `now >= expires_at`. Un NBT invalide
  n'est ni réparé ni réécrit.
- `block_entity_update_tag` renvoie une **vue publique** : owner, nom,
  `created_at`, `expires_at` et `protected`, mais **aucun item et aucun XP**.
  Le tag de chunk atteint tous les joueurs qui voient la chunk ; l'inventaire
  d'une tombe reste donc côté serveur. Le client stocke cette vue dans sa copie
  de `nbt` ; rien ne la dessine. Un payload invalide n'est pas publié.

## Chemin de mort

Le hook `player_died` reçoit l'UUID du joueur, pas un `PlayerRef` : le mod le
résout par `host.player(uuid)`. Il ignore les morts de créatif, de spectateur et
les mondes où `keep_inventory` est vrai, car le jeu ne prend pas l'inventaire
dans ces cas.

Ordre exact :

1. Lire `player.inventory_slots(host)` (41 slots, stacks avec composants) et
   `player.experience(host)`. Si l'un des deux manque, **rien n'est fait**.
2. Valider et encoder chaque stack (`ItemStack::to_nbt`), trier par slot. Si un
   stack ne s'encode pas, **rien n'est fait**.
3. Calculer la position de mort (`entity.position`), puis scanner de `floor(y)`
   à `floor(y) + 8` pour le premier bloc `replaceable` (air, herbe, eau, neige).
   Si aucun, **rien n'est fait** : l'inventaire reste au joueur.
4. Placer `gravestone:grave` avec `level.set_block`, vérifier que
   `host.block_entity` existe et que son type est le nôtre, puis écrire le
   compound avec `replace_data`. Si une étape échoue, le bloc est retiré et
   **rien n'est vidé**.
5. Vider les slots capturés dans `host.transaction` avec
   `player.set_inventory_slot(slot, None)`. La transaction couvre les
   inventaires : un refus sur un slot remet les précédents. En cas d'échec, le
   bloc est retiré et l'inventaire est conservé.
6. Remettre la barre d'XP visible à zéro (`set_experience_levels(0)` puis
   `set_experience_points(0)`). Si le joueur refuse, la tombe perd sa copie de
   l'XP quand la barre n'est pas visiblement vide, pour éviter un doublon.
7. Envoyer au joueur une ligne de feedback avec la position, le nombre de
   stacks et l'XP.

Une mort sans objet et sans XP ne crée pas de tombe. Une mort dans le vide ou
dans un endroit sans bloc remplaçable ne vide pas l'inventaire : c'est une
conséquence assumée du contrat « on ne vide que si la capture a réussi ».

**Dépendance non validée en jeu :** le SDK n'expose pas de
`create_block_entity`. Le chemin repose sur `Level.set_block`, qui doit créer le
block entity du bloc déclaré. Le code le vérifie juste après et annule la
capture s'il est absent, mais seul un lancement dans un vrai monde peut le
confirmer.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/gravestone info` | 0 | Lit la tombe sous les pieds |
| `/gravestone info <x> <y> <z>` | 0 | Lit la tombe aux coordonnées, dimension d'exécution |
| `/gravestone restore` | 2 | Donne items + XP au joueur qui exécute |
| `/gravestone restore <x> <y> <z>` | 2 | Idem aux coordonnées |
| `/gravestone remove` | 2 | Supprime la tombe sous les pieds |
| `/gravestone remove <x> <y> <z>` | 2 | Supprime la tombe aux coordonnées |
| `/gravestone expire <ticks>` | 2 | Règle le TTL de la tombe sous les pieds |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. `expire` exige toujours un joueur. `info`, `restore` et `remove`
acceptent des coordonnées ; la dimension est celle de l'exécution, donc
`execute in minecraft:the_nether run gravestone restore …` fonctionne. Les
coordonnées sont bornées à ±30 000 000 avant tout accès au monde.

`restore` pré-valide **tous** les items avec `resolve_items` avant de donner
quoi que ce soit. Les dons et l'écriture « tombe consommée » se font dans une
transaction : si le joueur refuse un stack, tout est annulé et la tombe reste
intacte. Les stacks qui ne tiennent pas dans l'inventaire sont lâchés aux pieds
du joueur, comme `/give`. Une tombe vide (0 item, 0 XP) est refusée. Une tombe
corrompue est refusée avec l'erreur exacte ; `remove` reste possible pour la
nettoyer.

`remove` détruit les items et l'XP de la tombe (commande opérateur). Il affiche
le nombre de stacks et l'XP détruits ; un payload corrompu est signalé mais
n'empêche pas la suppression.

`expire <ticks>` :

- `ticks > 0` : `expires_at = game_time + ticks`, `protected = false` ;
- `ticks == 0` : `expires_at = 0`, `protected = true` (jamais) ;
- `ticks < 0` : refusé.

Le tick d'un block entity n'a pas de handle de niveau. Pour l'expiration, le
mod prend le niveau « in place » via `host.levels().list_levels()` et
`LevelRef::in_place`, puis `remove_block` si `!protected && expires_at > 0 &&
now >= expires_at`. Le chemin est donc persistant après redémarrage : le NBT
garde le TTL, le tick le réévalue quand le chunk est chargé.

## Tests

`cargo test` : **28 tests, 0 échec**. Couverture :

- round-trip NBT de tous les champs, y compris un items creux ;
- refus de version, UUID, XP, TTL, `protected`, nom et types invalides ;
- capacité 41 slots, slots dupliqués ou hors borne, items malformés ;
- courbe d'XP vanilla (`0`, `7`, `16`, `91`, `100`, `1000`) ;
- TTL/protection et expiration ;
- snapshot d'inventaire (tri, slots, XP négatif ramené à 0, refus de doublon,
  slot hors borne, count hors `1..=99`) ;
- résolution des stacks au restore (item inconnu refusé, durabilité conservée) ;
- choix de la position de tombe (premier bloc remplaçable, borne de 8 blocs) ;
- premier tick, ticks suivants en lecture seule, NBT invalide intact ;
- tag client : vue publique sans items/XP publiée, payload invalide non publié ;
- enregistrement des commandes (niveaux 0/2), parsing des coordonnées et des
  ticks, refus console et block entity étranger via `FakeHost`.

`FakeHost` ne fournit ni `player_inventory_slots`, ni `player_experience`, ni
`entity_position`, ni `block_states`, ni `LevelRef::set_block` : le chemin
complet de capture et le `restore` réel ne sont pas couverts par un faux monde.
Les briques pures (codec, snapshot, position, TTL, parsing) le sont. C'est une
limite du double de test, pas du mod.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/gravestone-p0`, SDK repris de `/work/sdk-spike/sable-spike/.horizon/sdk`
et jamais poussé dans le Vault.

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/gravestone.hmod
```

Les sorties exactes, la taille et le SHA-256 du paquet sont dans
`reports/workstreams/gravestone-p0.md`. Le README est embarqué dans le paquet,
donc y inscrire son propre digest créerait une référence circulaire.

## Limites

- **Pas de validation en jeu** : la création du block entity par `set_block`,
  la capture réelle à la mort, le feedback chat et la persistance après
  redémarrage n'ont pas été exercés dans un monde. `check` valide le paquet et
  les ids, pas le chargement.
- **`totalExperience` non réinitialisable** : le SDK expose
  `set_experience_levels` et `set_experience_points`, mais pas de setter du
  total. La barre visible est correcte ; le total caché peut diverger.
- **Pas de setter XP atomique** : la restauration passe par niveau + barre,
  calculés depuis le total stocké. Elle écrase l'XP visible gagnée après la
  mort ; c'est le comportement « restaurer l'instantané ».
- **Pas de vidage en une call** : `set_inventory_slot(slot, None)` slot par
  slot, dans une transaction. Le SDK n'a pas de `clear_inventory`.
- **Pas de création explicite de block entity** : dépendance à
  `Level.set_block` décrite ci-dessus.
- **Pas de composants résolus à l'info** : `info` valide la forme, pas les ids ;
  seul `restore` résout les items.
- **Pas de dimension dans le NBT** : la tombe est identifiée par son bloc et sa
  position ; `execute in` est nécessaire pour agir sur une tombe d'une autre
  dimension.
- **Pas de rendu** : cube `stone_bricks` générique, aucun modèle de tombe,
  aucun renderer, aucun texte flottant.
- **Pas de Curios/backpack** : seuls les 41 slots vanilla sont capturés.
- **Pas de base de données** : le NBT du chunk est la seule source de vérité.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## Namespace

Le manifeste utilise `id = "gravestone"` et **ne répète pas**
`namespaces = ["gravestone"]` : `cargo-horizon-mod` refuse la répétition
(`namespace gravestone is listed twice`), car l'id possède déjà son namespace.
Tous les ids (`gravestone:grave`, type et bloc) restent dans ce namespace.
