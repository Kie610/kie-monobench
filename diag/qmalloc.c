// 置かれ方をばらす malloc(調査用): 大きさの組ごとに口からでたらめに選び、解放した所を 0xDD で埋める
#define _GNU_SOURCE
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <pthread.h>
#include <errno.h>
#include <execinfo.h>
#define TB 14
#define TN (1<<22)
typedef struct{void*p;size_t n;void*b[TB];}FR; static FR*ft; static size_t fn; static __thread int busy; static int on;
#define W 64
#define MG 0xabcd1234u
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
static uint64_t rs; static char *cur, *end;
static void *slot[40][W]; static int nslot[40]; static void *fl[40][1<<16]; static int nf[40];
static uint64_t rnd(void){ if(!rs){ char*s=getenv("RSEED"); rs=(s?strtoull(s,0,10):7)*0x9E3779B97F4A7C15ull+1; } rs^=rs<<13; rs^=rs>>7; rs^=rs<<17; return rs; }
typedef struct { size_t n; uint32_t c, magic; } H;
static char *mm(size_t z){ char*p=mmap(0,z,3,MAP_PRIVATE|MAP_ANONYMOUS,-1,0); return p==MAP_FAILED?0:p; }
static void *sys(size_t n){ if(!cur||(size_t)(end-cur)<n){ cur=mm(64u<<20); if(!cur) return 0; end=cur+(64u<<20); } void*p=cur; cur+=n; return p; }
static void *put(char*p,size_t n,uint32_t c){ H*h=(H*)p; h->n=n; h->c=c; h->magic=MG; return p+16; }
static void *al(size_t n){
  if(n>(1u<<17)){ char*p=mm((n+8191)&~4095ull); if(!p){errno=ENOMEM;return 0;} return put(p+4080,n,99); }
  size_t s=32; int c=0; while(s<n+16){ s=(c&1)?s/3*4:s/2*3; c++; } s=(s+15)&~15ull;
  pthread_mutex_lock(&m);
  while(nslot[c]<W){ void*p; if(nf[c]>512){ int i=rnd()%nf[c]; p=fl[c][i]; fl[c][i]=fl[c][--nf[c]]; } else p=sys(s); slot[c][nslot[c]++]=p; }
  int i=rnd()%W; char*p=slot[c][i]; slot[c][i]=slot[c][--nslot[c]];
  pthread_mutex_unlock(&m); return put(p,n,c); }
void *malloc(size_t n){ char*p=al(n); if(p) memset(p,0xCD,n); return p; }
void free(void*p){ if(!p) return; H*h=(H*)((char*)p-16); if(h->magic!=MG) abort(); h->magic=0xdead;
  if(h->c==98) return; if(h->c==99){ munmap((char*)p-4096,(h->n+8191)&~4095ull); return; }
  memset(p,0xDD,h->n); int c=h->c;
  if(on && !busy && h->n>=40 && h->n<=6000){ busy=1; pthread_mutex_lock(&m); if(!ft) ft=mmap(0,sizeof(FR)*(size_t)TN,3,MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE,-1,0); FR*r=&ft[fn++%TN]; pthread_mutex_unlock(&m); r->p=p; r->n=h->n; memset(r->b,0,sizeof r->b); backtrace(r->b,TB); busy=0; return; }
  pthread_mutex_lock(&m); if(nf[c]<(1<<16)) fl[c][nf[c]++]=h; pthread_mutex_unlock(&m); }
void *calloc(size_t a,size_t b){ size_t n; if(__builtin_mul_overflow(a,b,&n)) return 0; char*p=al(n); if(p) memset(p,0,n); return p; }
void *realloc(void*p,size_t n){ if(!p) return malloc(n); size_t o=((H*)((char*)p-16))->n; void*q=malloc(n); if(q){ memcpy(q,p,o<n?o:n); free(p);} return q; }
int posix_memalign(void**o,size_t a,size_t n){ if(a<=16){ *o=malloc(n); return *o?0:ENOMEM; } char*b=mm(n+2*a+4096); if(!b) return ENOMEM; uintptr_t p=((uintptr_t)b+a+15)&~(a-1); *o=put((char*)p-16,n,98); return 0; }
void *aligned_alloc(size_t a,size_t n){ void*p=0; return posix_memalign(&p,a,n)?0:p; }
void *memalign(size_t a,size_t n){ return aligned_alloc(a,n); }
size_t malloc_usable_size(void*p){ return p?((H*)((char*)p-16))->n:0; }
#include <execinfo.h>
#include <signal.h>
#include <unistd.h>
#include <stdio.h>
#include <ucontext.h>
static void who(const char*w,uintptr_t v){ if(!ft) return; size_t N=fn<TN?fn:TN; for(size_t k=0;k<N;k++){ uintptr_t q=(uintptr_t)ft[k].p; if(v>=q&&v<q+ft[k].n){ dprintf(2,"FREED %s %lx in block %lx size %zu at:\n",w,v,q,ft[k].n); int n=0; while(n<TB&&ft[k].b[n]) n++; backtrace_symbols_fd(ft[k].b,n,2); return; } } }
static void onsig(int s, siginfo_t*i, void*u){ busy=1; { ucontext_t*c=u; static const char*nm[]={"r8","r9","r10","r11","r12","r13","r14","r15","rdi","rsi","rbp","rbx","rdx","rax","rcx","rsp"}; for(int k=0;k<15;k++){ dprintf(2,"REG %s %llx\n",nm[k],c->uc_mcontext.gregs[k]); who(nm[k],c->uc_mcontext.gregs[k]); } for(int k=0;k<12;k++){ uintptr_t r=c->uc_mcontext.gregs[k]; if((r>>40)!=0x7f||k==10) continue; int fd[2]; for(int j=0;j<64;j++){ uintptr_t v=0; if(pipe(fd)) break; if(write(fd[1],(void*)(r+8*j),8)==8) if(read(fd[0],&v,8)!=8) v=0; close(fd[0]); close(fd[1]); if((v>>40)==0x7f){ char b[40]; snprintf(b,40,"[%s+%x]",nm[k],8*j); who(b,v);} } } }  void*b[60]; int n=backtrace(b,60); dprintf(2,"CRASH sig %d addr %p\n",s,i->si_addr); backtrace_symbols_fd(b,n,2); _exit(139); }
__attribute__((constructor)) static void init(void){ void*b[4]; backtrace(b,4); struct sigaction a; memset(&a,0,sizeof a); a.sa_sigaction=onsig; a.sa_flags=SA_SIGINFO; sigaction(SIGSEGV,&a,0); sigaction(SIGBUS,&a,0); sigaction(SIGABRT,&a,0); on=1; }
