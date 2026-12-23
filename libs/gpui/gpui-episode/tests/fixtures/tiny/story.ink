// The library's tiny test story: one choice, a variable, a condition, tags for the stage and the hooks. CC0.
VAR lamps = 0
-> start

=== start ===
# scene: room
# shot: wide
Nothing moves here.
Fox: Hello. # play: fox twitch
* [Say hello] -> hello
* [Say nothing] -> quiet

=== hello ===
~ lamps = lamps + 1
Fox: Hi! # card: forecast sun,rain
-> den

=== quiet ===
Crickets chat. # hold: 2.5
-> den

=== den ===
{lamps > 0: You said hello.|You watched.}
When you are done talking, everything rests. # rest
-> END
