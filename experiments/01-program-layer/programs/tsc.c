// Reads the processor's own counter directly, without asking Linux.
#include <stdio.h>
#include <unistd.h>
#include <x86intrin.h>
int main(void){unsigned long long a=__rdtsc();sleep(2);printf("cycles during 2 s sleep: %llu\n",__rdtsc()-a);return 0;}
