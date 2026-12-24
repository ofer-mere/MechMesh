#include <stdio.h>
#include <time.h>
static double t(void){struct timespec x;clock_gettime(CLOCK_MONOTONIC,&x);return x.tv_sec+x.tv_nsec/1e9;}
int main(void){double a=t();while(t()-a<0.5);printf("waited %.3f\n",t()-a);return 0;}
