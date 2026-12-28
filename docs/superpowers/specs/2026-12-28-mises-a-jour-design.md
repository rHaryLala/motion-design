# Mises à jour automatiques

**Demande.** « Il faut juste que le logiciel fait une recherche de mise à jour automatique directement sur son interface. Et s'il y a une nouvelle mise à jour, comme Claude Code, il faut juste relancer. »

**Ce que voit l'utilisateur.** Rien tant qu'il est à jour ou hors ligne. Sinon, la nouvelle version se télécharge pendant qu'il travaille, puis un bouton « Redémarrer pour mettre à jour » apparaît en haut, à l'accueil comme dans l'éditeur. Un clic propose d'enregistrer si besoin, puis rouvre le logiciel sur le même projet. S'il ne clique pas, la version est prise au démarrage suivant. La fenêtre « ? » dit la version, permet de chercher tout de suite, et de couper la recherche automatique.

## Approches

1. **Remplacer le programme sur place.** Habituel, mais un Mac peut le refuser (« Gestion des apps »), et un dossier protégé aussi.
2. **Ranger les versions à part, le programme installé passe la main** (retenue). Marche où que soit le logiciel, sans mot de passe ; une version qui ne démarre pas est laissée de côté.
3. **Ouvrir la page de téléchargement.** Simple, mais c'est l'installation à la main dont on ne veut plus.

## Où, et quoi

- Les versions sont celles que l'utilisateur publie sur GitHub (Releases du dépôt public). Quand il publie, GitHub fabrique Mac et Windows et joint les fichiers ; `mise-a-jour.json` en dernier, donc une version à moitié prête n'est jamais proposée.
- Un paquet par système : la liste des fichiers, leur empreinte, et seulement ce qui change. Les données de la voix et du détourage (322 Mo) sont reprises dans le programme en place. `tools/donnees.txt` garde leurs empreintes : une donnée nouvelle est mise dans le paquet.
- Téléchargement par morceaux de 2 Mo, repris là où il s'est arrêté. Tout est vérifié par empreinte SHA-256 avant d'être gardé, et les échanges passent par HTTPS.

## Rangement

`<données du logiciel>/versions/1.1.0/` : écrit d'abord sous un autre nom, renommé une fois complet. `essais` compte les démarrages non confirmés : au deuxième, la version n'est plus lancée. Une version confirmée efface les plus anciennes.

## Installé dans Windows

**Demande.** « Fais que le logiciel soit vraiment installé dans Windows. »

Un installateur (NSIS), pour la personne connectée : pas de mot de passe, menu Démarrer, Bureau, projets `.motion` ouverts d'un double-clic, désinstallation depuis les paramètres. Le programme est dans un dossier où il a le droit d'écrire : une mise à jour qui a montré qu'elle marche prend donc sa place, d'un coup, et sa copie à part est effacée. Sur un Mac, le système protège les applications installées : la nouvelle version y reste à part, et le Mac ne compte qu'une fois les données communes.

Écartés : une installation pour tous les comptes (mot de passe à chaque fois), un paquet du Microsoft Store ou MSIX (refusé sans signature payante).

## Confiance

Qui peut publier une version sur ce dépôt GitHub peut mettre à jour les logiciels installés : c'est ce compte qu'il faut protéger. Une signature à part demanderait une clé que personne n'aurait où garder.

## Ce que ça ne fait pas

Pas de compte, pas d'envoi d'informations : le logiciel lit un fichier, c'est tout. Pas de retour à une version choisie, pas de canal d'essai.
