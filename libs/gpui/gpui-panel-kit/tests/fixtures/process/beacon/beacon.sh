# shellcheck shell=sh
# The kit's process fixture: answers the host's first line, sends a frame, a line that is not JSON,
# a method the host does not know and a frame for a view nobody declared, echoes each feed it is sent, and exits when
# its stdin closes.
IFS= read -r first
case "$first" in
  *'"method":"initialize"'*) printf '%s\n' '{"method":"status.set","params":{"id":"hello","text":"initialized","tone":"success"}}' ;;
esac
printf '%s\n' 'this line is not JSON'
printf '%s\n' '{"method":"view.splat","params":{}}'
printf '%s\n' '{"method":"view.frame","params":{"viewId":"nowhere","mimeType":"image/png","data":"AAAA"}}'
printf '%s\n' '{"method":"view.frame","params":{"viewId":"dot","mimeType":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="}}'
while IFS= read -r line; do
  case "$line" in
    *'"method":"feed"'*) printf '%s\n' '{"method":"status.set","params":{"id":"fed","text":"a feed came"}}' ;;
  esac
done
