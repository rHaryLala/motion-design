# Plan : Motion Design v1

Conception : `docs/superpowers/specs/2026-12-25-motion-design-design.md`

1. **Modèle et animation** (`motion-core/src/model.rs`, `anim.rs`) : projet, calques, valeurs
   animées, accélérations, animations toutes prêtes. Tests : interpolation, étalement
   lettre par lettre, aller-retour du fichier projet.
2. **Texte** (`text.rs`) : polices intégrées et système, mise en forme, découpage en lettres,
   mots et lignes. Tests : accents, alignement, découpage.
3. **Rendu** (`render/`) : projection 3D, formes, effets, globe, décors. Tests : pixels attendus,
   même image à deux tailles, image identique à chaque appel.
4. **Export** (`export/`) : conversion YUV, H.264, MP4, PNG. Vérification avec `ffprobe`
   et relecture des images, en 4K, en 16:9 et 9:16.
5. **Templates** (`templates.rs`) : trois familles, trois formats. Vérification à l'œil et tests
   (tous les templates rendent une image non vide dans chaque format).
6. **Interface** (`motion-app`) : accueil, aperçu manipulable, calques, réglages, timeline, export,
   historique, sauvegarde automatique. Vérification en pilotant la vraie fenêtre.
7. **Windows** : compilation croisée, essai sous Wine, README en français, envoi du `.exe`.
