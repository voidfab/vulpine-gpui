# shellcheck shell=sh
# The kit's cap fixture: one stdout line of 17 MB (over the 16 MiB cap) and a long stderr line, then
# a status.
head -c 17000000 /dev/zero | tr '\0' 'a'
printf '\n'
head -c 100000 /dev/zero | tr '\0' 'e' >&2
printf '\n' >&2
printf '%s\n' '{"method":"status.set","params":{"id":"s","text":"after the big line"}}'
while IFS= read -r _; do :; done
