# shellcheck shell=sh
# The kit's environment fixture: one status naming every environment variable it was given, then it
# waits for its stdin to close.
names=$(env | sed 's/=.*//' | sort | tr '\n' ' ')
printf '{"method":"status.set","params":{"id":"names","text":"%s"}}\n' "$names"
while IFS= read -r _; do :; done
