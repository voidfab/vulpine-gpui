# shellcheck shell=sh
# The kit's crash fixture: one status, then a failure with a line on stderr.
IFS= read -r _
printf '%s\n' '{"method":"status.set","params":{"id":"s","text":"about to fall"}}'
echo 'warming up' >&2
echo 'boom: the sky fell' >&2
exit 3
