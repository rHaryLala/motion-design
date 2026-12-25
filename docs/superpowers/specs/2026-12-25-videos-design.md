# Importer des vidéos

Approuvé le 25 décembre 2026 (« Construire comme ça »).

## Pourquoi

Faire de vrais Reels : une vidéo filmée au téléphone, ou un écran enregistré, avec les titres animés,
les transitions et la musique du logiciel par-dessus. Toujours sans internet et sans rien installer.

## Ce que la personne voit et fait

- **Ajouter.** Un bouton « Importer une vidéo… », ou le fichier glissé depuis l'Explorateur. Lâchée sur une
  photo qui ne remplit pas toute l'image, la vidéo la remplace ; pendant le survol, le nom de la photo visée
  s'affiche. Le bouton « Remplacer » d'une photo accepte aussi une vidéo, et inversement.
- **Où elle se place.** Proche du format du projet, elle remplit l'image et se range derrière les textes
  (mais devant les fonds pleins). Sinon elle tient en entier au centre, devant. Dans une scène vide, la scène
  prend la durée de la vidéo.
- **Animer.** C'est un calque « photo » dont l'image bouge : mêmes effets, entrées, sorties, coins, couleurs.
- **Couper.** Le bord gauche de sa barre saute le début sans décaler la suite ; le bord droit coupe la fin ;
  « S » coupe en deux. Dans les réglages, une bande d'images montre le passage choisi, qu'on fait glisser.
- **Adapter la scène à la vidéo.** Un bouton donne à la scène la durée de ce qui reste de la vidéo.
- **Finir.** Trop courte, elle reste sur sa dernière image, ou reprend au début du passage choisi (« En boucle »).
- **Son.** Attaché à la vidéo : volume, muet. Il s'entend à la lecture et à l'export.
- **Aperçu.** Une copie légère se prépare en tâche de fond, avec son avancement affiché. La vidéo est utilisable
  tout de suite. À l'arrêt, l'image affichée vient du fichier d'origine.
- **Export.** Toujours depuis le fichier d'origine.
- **Fichier déplacé.** Le projet garde l'emplacement de la vidéo, pas la vidéo. À l'ouverture, on la cherche là,
  puis à côté du projet. Introuvable : le logiciel le dit et propose de la retrouver. L'export refuse de
  partir tant qu'une vidéo visible manque, au lieu de produire une image vide.

## Ce qui se lit

MP4, MOV, M4V, MKV en H.264 (8 et 10 bits) ou H.265 (8 et 10 bits), rotation du téléphone et cadence variable
comprises. Le HDR des téléphones (HLG, PQ) est ramené à des couleurs normales. Son : AAC, MP3, Opus, Vorbis,
FLAC, PCM. VP9, AV1, ProRes et autres : message clair qui nomme le format. Vingt minutes au plus.

## Pas dans cette étape

Ralenti, accéléré, suppression du fond, plusieurs pistes de son, incrustation des sous-titres.

## Approches étudiées

1. **Décodeurs écrits en Rust, compris dans le logiciel** — choisi. Comparés à FFmpeg octet par octet sur six
   vidéos, dont celle de l'utilisateur : identiques. HD ≈ 165 images/s, 4K ≈ 32 à 64 images/s sur 4 cœurs.
2. Lecteur de Windows (Media Foundation) : plus rapide, mais il dépend du PC (H.265 souvent payant) et ne se
   vérifie pas ici.
3. OpenH264, déjà présent pour l'export : échoue dès que la vidéo contient des images B, donc sur la plupart
   des fichiers.

Fichier d'origine laissé à sa place plutôt que copié dans le projet : une minute de 4K pèse des centaines de Mo.

## Construction

- **Un calque vidéo est un calque image** avec un « passage » en plus : décalage dans le fichier, boucle, volume,
  muet. Tout ce qui marche sur une photo marche sans code en double.
- **Lecture des fichiers.** Notre propre lecture des conteneurs MP4 et MKV : position, instant et type de chaque
  image, sans parcourir les données. symphonia ne donne ni la rotation ni l'ordre d'affichage des MP4 ; il ne
  sert que pour le son.
- **Image à un instant donné.** Trois besoins : *brouillon* (copie légère, lecture fluide), *arrêt* (une image de
  l'original, trouvée depuis l'image complète qui précède), *export* (suite d'images de l'original partagée
  entre les cœurs, chaque image décodée une fois).
- **Copie légère.** Images JPEG à accès direct, au plus 1600 pixels de long et 30 par seconde environ, dans le
  dossier de données du logiciel ; gardée d'une ouverture à l'autre ; 3 Go au plus, les plus anciennes partent.
- **Couleurs.** Conversion d'après les indications du fichier (BT.601, 709, 2020 ; plage limitée ou complète).
- Format de projet 3. Une ancienne version du logiciel refuse le fichier avec un message clair.
