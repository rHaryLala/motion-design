# Motion Design : conception de la version 1

## Intention

Un logiciel de motion design, écrit en Rust, qui fonctionne sans aucune connexion et qu'on
prend en main sans formation. Les vidéos visées par l'utilisateur :

- titres cinétiques modernes et épurés (« Modern Clean Typography, Kinetic Titles ») ;
- intro de journal du matin (« Morning News Intro ») ;
- intro de flash info (« Intro Breaking News »).

Ces trois fichiers sont sur le PC de l'utilisateur et n'ont pas pu être consultés : leur style
est déduit des titres et des codes habituels de ces genres.

**Référence principale, vue image par image** : un Reel vertical envoyé par l'utilisateur.

- Une suite d'affiches de 1,5 à 2,5 s : papier crème, noir, vermillon, disque central,
  photo détourée en noir et blanc tramé, petits signes graphiques, mot géant coupé en bas.
- Typographie serrée : une ligne fine puis une ligne grasse, révélées mot par mot du flou au net.
- Transition : tout le contenu file vers le haut ou la gauche en accélérant, avec un flou de
  mouvement, pendant que le fond change de couleur en deux ou trois images.
- L'éditeur visible à l'écran : sombre, accent jaune-vert, clips colorés par type, courbe
  d'accélération, pastilles des couleurs du projet.

## Objectifs

- Ouvrir le logiciel, choisir un template, changer les textes et les couleurs, exporter.
- Créer à partir de zéro : textes, formes, images, décors animés, globe.
- Animer en un clic (entrée, boucle, sortie) ou à la main (images clés).
- Exporter en MP4 jusqu'à la 4K, 60 images/s, ou en images PNG transparentes.
- Le rendu exporté est celui de l'aperçu.
- Cible principale : Windows. Le même code compile sous Linux et macOS.

## Hors périmètre de la v1

Son et musique, import de vidéo, vraie scène 3D avec caméra, plugins After Effects, détourage
automatique des photos (les images PNG transparentes sont acceptées), création par IA.

## Ce qui serait un échec

- Devoir installer FFmpeg, un compte ou une connexion.
- Une interface qui oblige à comprendre les images clés avant d'obtenir une belle vidéo.
- Un export différent de l'aperçu.

## Approches envisagées

| Approche | Pour | Contre |
|---|---|---|
| **Rendu processeur (tiny-skia), interface egui** (retenue) | Même image partout, aucun souci de pilote graphique, testable automatiquement | Export 4K plus lent qu'avec une carte graphique |
| Rendu carte graphique (wgpu/vello) | Très rapide | Résultat variable selon les pilotes, impossible à vérifier ici sur Windows |
| Interface web embarquée (Tauri) | Interface riche | Deux moteurs de rendu, dépend du navigateur du système |

Choix fait par le constructeur : l'utilisateur a demandé un résultat (hors ligne, simple, 4K)
et Rust, sans se prononcer sur la technique.

## Fonctionnement

- **Scènes :** la vidéo est une suite de scènes, comme des diapositives. On les ajoute depuis une
  bibliothèque, on les duplique, on les réordonne. Chaque scène a son fond, sa durée, ses calques
  et sa transition vers la suivante (coupe, fondu, balayage, volet, zoom).
- **Photos :** noir et blanc, deux tons, trame d'imprimerie, contour de papier découpé.
- **Accueil :** galerie de templates avec aperçu, choix du format (16:9, 9:16, 1:1).
- **Écran principal :** calques à gauche, aperçu au centre, réglages à droite, timeline en bas.
- **Panneau rapide :** sans sélection, il liste tous les textes et toutes les couleurs du projet.
  Changer une couleur la change partout où elle est utilisée.
- **Animations toutes prêtes :** fondu, glissement, dévoilement, zoom, pop, rebond, rotation,
  bascule 3D, flou, machine à écrire, espacement, volet. Elles s'appliquent au calque entier, par ligne,
  par mot ou par lettre.
- **Images clés :** un losange à côté de chaque propriété. Une propriété déjà animée enregistre
  une image clé à chaque modification. Accélération douce par défaut.
- **Style « news » :** épaisseur et inclinaison 3D, reflet lumineux, halo, ombre, globe en rotation,
  bandeau défilant, faisceaux et particules, flou de mouvement.
- **Sécurité :** annulation, sauvegarde automatique avec récupération après une fermeture imprévue.

### Glisser-déposer

Demande explicite de l'utilisateur, et geste principal de l'interface :

- une animation ou un effet se dépose sur un calque, dans l'image ou sur sa ligne de la timeline ; le résultat se joue aussitôt ;
- un élément se dépose sur l'image, ou dans la timeline à l'instant visé ;
- un modèle se dépose entre deux scènes ;
- calques et scènes se rangent en les glissant ;
- une image se dépose depuis l'Explorateur.

La cible s'éclaire pendant le geste. Chaque dépôt s'annule d'un Ctrl+Z.

## Contraintes techniques

- Deux crates : `motion-core` (modèle, rendu, export, templates, sans interface) et `motion-app`.
- Polices libres (licence OFL) intégrées, plus les polices installées sur l'ordinateur.
- MP4 : H.264 par OpenH264 compilé dans le logiciel, conteneur écrit par nos soins, BT.709.
- Les images importées sont enregistrées dans le fichier projet `.motion`, qui reste déplaçable.

## Laissé au constructeur

Couleurs de l'interface, raccourcis clavier, noms des templates, réglages par défaut.
