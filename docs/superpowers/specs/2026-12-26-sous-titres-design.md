# Sous-titres automatiques, modifiables comme dans Premiere Pro

Validé dans la conversation le 26 décembre 2026 : « Oui c'est bon. Mais il faut que tu me laisses modifier comme dans Premiere Pro. »

## Pourquoi

Les vidéos de l'Université Adventiste Zurcher parlent français ou anglais et se regardent souvent sans le son. Aujourd'hui, il faut
taper le texte et appuyer sur Espace à chaque mot. Le logiciel doit écouter la voix, écrire le texte, placer chaque mot, puis laisser
la main : corriger, déplacer, étirer, couper, fusionner, changer le style.

## Ce que la personne voit

1. **Un bouton « Sous-titres automatiques »** sur une vidéo qui a du son, sur un son importé, et dans l'onglet « Sous-titres ». Une
   barre montre l'avancée, avec « Annuler ». La langue est reconnue toute seule.
2. **Un onglet « Sous-titres » à gauche**, comme le panneau Texte de Premiere : un sous-titre par ligne avec ses instants. On clique
   pour y aller, on écrit pour corriger. Boutons : ajouter, couper au curseur, fusionner avec le suivant, supprimer, tout remplacer.
3. **Une piste en haut de la timeline**, comme la piste C1 : un bloc par sous-titre. On le glisse, on tire ses bords, on le coupe, on le
   supprime. Les blocs s'aimantent aux mots dits, à la tête de lecture et aux bords voisins, et ne se chevauchent jamais.
4. **Les réglages à droite** quand un sous-titre est choisi : style, police, taille, couleurs, contour, ombre, fond, position, majuscules.
   « Tous les sous-titres » ou « Seulement celui-ci ». La position se change aussi en glissant le texte dans l'aperçu.
5. Dans « Caler les mots sur ma voix », un bouton **« Écouter ma voix »** place les mots sans appuyer sur Espace.

## Les cinq styles

| Style | Apparence | Découpage |
|---|---|---|
| **Documentaire** (au départ) | petit, blanc, sans fond ; ombre douce et bord sombre très fin ; fondu | phrases, deux lignes au plus |
| Mot en couleur | gros, contour noir, le mot dit prend la couleur | quelques mots |
| Un mot à la fois | un seul mot, très gros | quelques mots par bloc |
| Mot encadré | le mot dit reçoit un cadre plein | quelques mots |
| Classique | petit, blanc, sur une bande sombre arrondie | phrases, deux lignes au plus |

En vidéo verticale, le texte se place plus haut : le bas est caché par les boutons des réseaux.

## Règles

- Un sous-titre venu d'une voix est rangé **au temps de cette voix**. Déplacer, couper, ralentir ou dupliquer la vidéo le déplace, le
  raccourcit ou le duplique sans rien recalculer. Une partie coupée cache ses sous-titres ; la rallonger les ramène.
- Un sous-titre écrit à la main est rangé au temps de la vidéo entière.
- Corriger un texte garde l'instant des mots inchangés ; les mots nouveaux se répartissent entre leurs voisins.
- Changer de style redécoupe les phrases, sauf si la personne a déjà déplacé, coupé ou fusionné : on garde alors son découpage. Un bouton
  « Redécouper » reste disponible. Les corrections de texte survivent toujours.
- Écouter à nouveau remplace les sous-titres de cette voix ; Ctrl+Z revient en arrière.
- Taille et position sont des parts de l'image : un changement de format garde des sous-titres bien placés.

## Moteur

Reconnaissance : **Parakeet TDT 0.6b v3** (NVIDIA), version réentraînée « Ultra » (moondream), export ONNX d'Olicorne. CC BY 4.0 :
les auteurs sont cités et la modification signalée dans le guide. Poids arrondis à un pas de 0,35 fois leur valeur moyenne par
sortie, rangés sur 8 bits puis compressés : environ 289 Mo. Mesures sur 21 minutes, 170 enregistrements, mots faux :

| Moteur | français, accent africain | français lu | anglais lu | Taille |
|---|---|---|---|---|
| **retenu** | 4,2 % | 3,8 % | 3,8 % | ≈ 289 Mo |
| non réduit | 4,4 % | 3,5 % | 3,7 % | 2,4 Go |
| 8 bits du commerce | 3,7 % | 3,9 % | 4,1 % | 650 Mo |
| ternaire « Redux » | 7,9 % | 6,2 % | 4,4 % | ≈ 150 Mo |
| FastConformer 4 langues | 11,6 % | 7,4 % | 6,3 % | ≈ 120 Mo |

### Approches écartées

- **Whisper** : beaucoup plus lent, et l'heure des mots est approximative.
- **Redux** : deux fois plus léger, mais près de deux fois plus de fautes en français avec accent africain.
- **Un fichier à part** à côté du logiciel : un oubli en le copiant casserait les sous-titres. Tout reste dans le seul `.exe`.
- **Un calque texte par sous-titre** : cent calques dans la timeline, et rien ne suit la vidéo.

## Limites annoncées

Pas de malgache, pas de traduction. Plus de fautes avec du bruit, une musique forte, plusieurs voix à la fois. Une boucle n'est
sous-titrée qu'à son premier passage.

## Hors sujet

Fichier `.srt`, montage en supprimant du texte, reconnaissance de la personne qui parle, micro.
