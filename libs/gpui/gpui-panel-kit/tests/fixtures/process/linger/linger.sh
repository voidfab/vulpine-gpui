# shellcheck shell=sh
# The kit's stop fixture: starts a child of its own, says so, and never exits on its own (it ignores
# stdin closing and TERM), so only a kill of its process group ends both.
sleep 600 &
printf '{"method":"status.set","params":{"id":"s","text":"child %s"}}\n' "$!"
trap '' TERM
while true; do sleep 1; done
