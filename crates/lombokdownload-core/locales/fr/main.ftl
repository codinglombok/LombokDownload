# LombokDownload — fr
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Démarrage du téléchargement : {$url}
download-complete = Téléchargement terminé : {$url} ({$bytes} octets)
download-failed = Échec du téléchargement : {$url} — {$error}
retry-attempt = Nouvelle tentative (essai {$attempt} sur {$max}) : {$error}
server-file-changed = Le fichier sur le serveur a changé ; reprise depuis le début : {$url}
range-not-supported = Le serveur ne gère pas les plages d'octets ; flux unique utilisé : {$url}
checksum-mismatch = Somme de contrôle incorrecte : attendu {$expected}, obtenu {$actual}
checksum-ok = Somme de contrôle vérifiée : {$file}
batch-started = Démarrage d'un lot de {$count} fichiers
batch-finished = Lot terminé : {$succeeded} réussis, {$failed} échoués sur {$total}
file-paused = Tâche {$id} en pause
file-resumed = Tâche {$id} reprise
concurrency-updated = Téléchargements simultanés définis à {$max}
log-rotated = Journal basculé vers {$file}
ssrf-blocked = Cible réseau privé bloquée : {$url}
path-traversal-blocked = Chemin de sortie dangereux bloqué : {$path}
resume-started = Reprise du téléchargement : {$url}
