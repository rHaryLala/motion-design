# Son et musique : conception

## Intention

Demande de l'utilisateur : « Ajouter le son », en réponse à la proposition « importer une musique, la voir dans la timeline et l'exporter avec la vidéo ». Une vidéo de motion design se cale sur sa musique ; sans son dans le logiciel, il faut repasser par un autre.

## Objectifs

- Importer un son (MP3, WAV, M4A/AAC, OGG, FLAC, AIFF ; 20 minutes au plus) par un bouton, ou en le glissant depuis l'Explorateur.
- Le voir sous les calques, sur la même règle de temps, avec son onde. La timeline montre une scène à la fois : la piste montre donc la partie du son entendue dans cette scène.
- L'entendre pendant la lecture, synchronisé avec l'image.
- L'exporter dans le MP4, lisible partout. Une suite d'images PNG reçoit un fichier `son.wav`.
- Superposer plusieurs sons.

## Hors périmètre

Détection du rythme, effets sonores fournis, courbes de volume, enregistrement au micro.

## Ce qui serait un échec

- Un décalage perceptible entre le son et l'image, dans l'aperçu ou dans l'export.
- Un export qui sonne autrement que l'aperçu.
- Un PC sans carte son sur lequel le logiciel ne démarre plus.

## Approches envisagées

- **Où vit le son.** Dans une scène (il se coupe à chaque transition) ou dans la vidéo entière. Retenu : la vidéo entière, comme dans les logiciels de montage.
- **Encodage AAC.** Encodeur de Windows (absent sous Linux, donc non testable ici), encodeurs tout en Rust (récents, peu éprouvés) ou FDK AAC (C, éprouvé, compilé dans le programme). Retenu : FDK AAC, avec sa licence jointe.
- **Lecture.** `rodio` ou `cpal`. Retenu : `cpal`, plus bas niveau, car le mélangeur est le nôtre et sert aussi à l'export.

## Fonctionnement

- `Project.sounds` : liste de `Sound { id, name, audio, start, offset, len, volume, fade_in, fade_out, looped, muted }`. `start` est en temps de la vidéo.
- Un son s'arrête au plus tard à la fin de la vidéo. Le fondu de sortie s'applique à cette fin réelle : la musique finit en douceur même si on change la durée des scènes.
- Le fichier d'origine est conservé dans le projet, comme les images. Il est décodé en 48 kHz stéréo à l'ouverture.
- `audio::mix` additionne les sons et adoucit les dépassements. La lecture et l'export appellent cette même fonction.
- En boucle, un son dure jusqu'à la fin de la vidéo, même si elle s'allonge.
- L'essai d'une animation reste muet ; seule la lecture de la vidéo joue les sons.
- L'image suit l'horloge de l'application. Le son se recale dès que l'écart dépasse 50 ms.
- À l'import, un son de plus de dix secondes est une musique et part du début. Un son plus court est un bruitage et se place à la tête de lecture.
- Dans le MP4, le retard propre à l'encodeur AAC est compensé par une liste de montage (`elst`).

## Étapes

1. Moteur : modèle, décodage, rééchantillonnage, mélange.
2. Export : AAC, deuxième piste du MP4, `son.wav`.
3. Lecture dans l'application.
4. Interface : import, piste, réglages, raccourcis.
5. Vérification sous Linux et Windows (Wine), livraison.
