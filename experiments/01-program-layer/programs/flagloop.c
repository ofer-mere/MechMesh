// One thread spins on a flag without any system call; another sets it after 1 s.
#include <pthread.h>
#include <stdio.h>
#include <unistd.h>
static volatile int flag;
static void*w(void*a){(void)a;sleep(1);flag=1;return 0;}
int main(void){pthread_t p;pthread_create(&p,0,w,0);while(!flag);puts("flag seen");pthread_join(p,0);return 0;}
