// The shared core in ../../bridge. Every returned string must go back to reset_bell_free.
char *reset_bell_sources(void);
char *reset_bell_process(const char *input);
void reset_bell_free(char *text);
