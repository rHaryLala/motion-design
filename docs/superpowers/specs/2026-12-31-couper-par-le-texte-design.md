# Couper une vidéo par son texte — conception

Demande : effacer une phrase dans ce qui est dit, et que la vidéo se coupe toute seule.

## Ce que voit la personne

- Onglet « Paroles », ou « Couper par le texte » au clic droit d'une vidéo ou d'un son : tout ce qui est dit, avec ses
  silences.
- Glisser sur des mots, puis Suppr : ils quittent la vidéo ; l'image, le son et les sous-titres se rapprochent.
- Un passage retiré reste barré ; un clic le remet.
- « Enlever les silences… » montre en rouge ce qui va partir, dans le texte et dans la timeline, avant de le faire.
- Français et anglais, hors ligne. Pas de malgache.

## Construction

- **Le texte appartient au fichier, pas à la vidéo.** Il couvre tout le fichier sans trou : mots, silences, bruits. Ce
  qui est retiré se déduit des clips : une coupe faite à la main dans la timeline se voit donc aussi dans le texte.
- **Les silences se mesurent dans le son**, pas dans ce que l'écoute a écrit. Une voix lointaine que l'écoute n'a pas
  comprise est un « bruit » : elle n'est jamais enlevée avec les silences.
- **Une coupe tombe au creux du son entre deux mots**, pour ne rogner ni l'un ni l'autre.
- **Ce qui est coupé ensemble** : tous les clips de cette voix et ce qui leur est lié. Musique, titres et plans posés
  dessus raccourcissent sans être coupés ; ce qui n'était que sur le passage part avec lui, et on le nomme.
- Les morceaux d'un même son partagent une ligne de la timeline.
- Le champ est facultatif dans le fichier du projet : une version plus ancienne l'ignore et ouvre le projet.

## Non prévu

Corriger un mot dans cette page (cela se fait dans les sous-titres), reconnaître qui parle, retirer seul les « euh ».
