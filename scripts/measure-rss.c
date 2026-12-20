/* Linux measurement utility. Compiled only for benchmarking, not in the engine. */
#define _DEFAULT_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) { fprintf(stderr, "usage: measure-rss COMMAND [ARGS...]\n"); return 2; }
    pid_t child = fork();
    if (child < 0) { perror("fork"); return 1; }
    if (child == 0) { execvp(argv[1], argv + 1); perror("exec"); _exit(127); }
    int status;
    struct rusage usage;
    while (wait4(child, &status, 0, &usage) < 0) {
        if (errno != EINTR) { perror("wait4"); return 1; }
    }
    printf("peak_rss_KiB=%ld\n", usage.ru_maxrss);
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    return 1;
}
