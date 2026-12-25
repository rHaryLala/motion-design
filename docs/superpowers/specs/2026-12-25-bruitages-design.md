# Bruitages à glisser — conception

Approuvée dans la conversation (« Construire comme ça »).

**Pourquoi :** une intro ou un titre cinétique sans bruitage paraît inachevé. Trouver des sons libres de droits, puis les
caler à la main, prend plus de temps que l'animation. Ici, on glisse un son sur un titre et il tombe juste.

## Ce que voit la personne

- Un cinquième onglet, « Sons », à gauche : 16 bruitages en quatre groupes. Un clic fait écouter, on glisse pour poser,
  « + » pose à la tête de lecture.
  - Passages : Whoosh, Whoosh long, Balayage, Glitch.
  - Impacts : Impact, Coup sec, Grave, Métal.
  - Montées : Montée, Montée longue, Aspiration.
  - Petits sons : Clic, Pop, Touche, Ding, Alerte info.
- **Lâché sur un calque** (dans l'image ou dans la timeline), le moment fort du son tombe quand le calque arrive. Le son lui
  est attaché : déplacer, retarder, copier, supprimer le calque ou sa scène, « Caler sur le rythme », il suit. Un calque
  caché se tait.
- **Lâché entre deux scènes**, il se cale sur la transition et suit les durées des scènes.
- **Lâché sur la ligne des sons**, il est libre, avec l'aimant des sons.
- À droite : écouter, volume, moment (arrivée ou départ du calque), décalage, remplacer par un autre bruitage, détacher.
  Glisser sa barre dans la timeline change son décalage.
- Tous les bruitages tiennent sur une ligne ; ceux qui se chevauchent passent sur une deuxième, puis une troisième.

## Mes sons

Demandé après l'écoute : « Garder mais je pense prendre des sons et l'importer par moi-même ».

- Sous les 16 bruitages, une partie « Mes sons » : bouton « Importer », ou fichiers et dossiers glissés depuis l'Explorateur
  sur l'onglet. Ils y restent d'un projet à l'autre : le logiciel en garde une copie dans son propre dossier.
- Ils s'écoutent, se glissent et s'attachent exactement comme les autres. Leur moment fort est trouvé tout seul : l'attaque
  la plus forte, ou le sommet pour un son qui monte. Un son de plus de dix secondes commence simplement à l'arrivée.
- Tirer les bords de la barre garde une partie du fichier ; si le moment fort n'y est plus, le plus fort du reste le remplace.
- Un fichier son glissé de l'Explorateur directement sur un calque s'y attache.
- Clic droit : retirer de « Mes sons ». Les projets qui s'en servent gardent le leur.

## Non prévu

Bouton « Sonoriser » (proposé, remis à plus tard), sons enregistrés, réglage de hauteur ou de durée, écho, modèles déjà
sonorisés, bruitage répété à chaque lettre.

## Ce qui serait un échec

- Un son qui tombe à côté, ou qui se décale après une modification.
- Un son « de vieux jeu vidéo » : trop pur, trop sec, trop aigu. La personne écoute et valide avant la suite.
- Un impact inaudible sur un téléphone, faute de médiums.

## Approches

1. **Sons calculés par le logiciel** — retenue : aucun droit à vérifier, presque aucun poids, moment fort connu exactement.
2. Enregistrements libres : plus naturels pour les petits bruits, mais licences à vérifier un par un et réseau limité ici.

Pour le placement : attacher le son à un calque ou à une transition (retenu), plutôt que le poser à un instant fixe qu'il
faudrait recaler après chaque changement.

## Choix de construction

- Un bruitage est rangé dans le projet comme un son importé (WAV) : le projet reste identique si une version suivante
  améliore les sons.
- `Sound.cue` garde le moment fort dans le fichier, l'attache et le décalage. `start` et `offset` en sont déduits après
  chaque changement ; le mélange, l'export et la timeline ne connaissent que `start`.
- Une montée plus longue que le temps disponible commence au milieu : c'est sa fin qui compte.
- Sons en 48 kHz stéréo, même volume ressenti, sans saturation, début et fin sans claquement, lisibles en mono.
- Je ne peux pas écouter : je mesure (volume, attaque, spectre, durée), et la personne juge.
