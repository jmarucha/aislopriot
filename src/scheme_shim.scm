;; Guile compatibility shim for running Aisleriot games under s7 Scheme

(define-macro (define-module . rest) '(values))
(define-macro (use-modules . rest) '(values))
(define-macro (define-public . rest) `(define ,@rest))
(define-macro (defmacro-public name args . body)
  `(define-macro (,name ,@args) ,@body))
(define-macro (defmacro name args . body)
  `(define-macro (,name ,@args) ,@body))

;; Guile fluid/encoding/module stubs
(define %default-port-encoding "UTF-8")
(define (fluid-set! . args) #f)
(define (current-module) (rootlet))

;; Guile copy-tree
(define (copy-tree x)
  (if (pair? x)
      (cons (copy-tree (car x)) (copy-tree (cdr x)))
      x))

;; Guile gettext / i18n stubs (English strings as-is)
(define (gettext msg . rest) msg)
(define (ngettext singular plural n . rest)
  (if (= n 1) singular plural))
(define (C_ ctx msg) msg)
(define (number->locale-string n . rest) (number->string n))

;; Guile convenience functions
(define (1+ x) (+ x 1))
(define (1- x) (- x 1))

(define (list-head lst k)
  (if (<= k 0)
      '()
      (cons (car lst) (list-head (cdr lst) (- k 1)))))

(define (list-copy lst)
  (if (pair? lst)
      (cons (car lst) (list-copy (cdr lst)))
      lst))

(define (delete x lst)
  (cond ((null? lst) '())
        ((equal? x (car lst)) (delete x (cdr lst)))
        (else (cons (car lst) (delete x (cdr lst))))))

(define (delq x lst)
  (cond ((null? lst) '())
        ((eq? x (car lst)) (delq x (cdr lst)))
        (else (cons (car lst) (delq x (cdr lst))))))

(define (filter pred lst)
  (cond ((null? lst) '())
        ((pred (car lst)) (cons (car lst) (filter pred (cdr lst))))
        (else (filter pred (cdr lst)))))

(define (any pred lst)
  (cond ((null? lst) #f)
        ((pred (car lst)) => (lambda (x) x))
        (else (any pred (cdr lst)))))

(define (every pred lst)
  (cond ((null? lst) #t)
        ((pred (car lst)) (every pred (cdr lst)))
        (else #f)))

(define (or-map pred lst)
  (cond ((null? lst) #f)
        ((pred (car lst)) => (lambda (x) x))
        (else (or-map pred (cdr lst)))))

(define (and-map pred lst)
  (cond ((null? lst) #t)
        ((null? (cdr lst)) (pred (car lst)))
        ((pred (car lst)) (and-map pred (cdr lst)))
        (else #f)))

(define (sort lst less?)
  (sort! (list-copy lst) less?))

(define (iota count . rest)
  (let ((start (if (pair? rest) (car rest) 0))
        (step (if (and (pair? rest) (pair? (cdr rest))) (cadr rest) 1)))
    (let loop ((i 0) (val start) (acc '()))
      (if (>= i count)
          (reverse acc)
          (loop (+ i 1) (+ val step) (cons val acc))))))

(define (append-map f . lists)
  (apply append (apply map f lists)))

;; Guile hash table wrappers (s7 uses hash-table-ref / hash-table-set!)
(define (hash-ref tbl key . default)
  (let ((val (hash-table-ref tbl key)))
    (if (and (eq? val #f) (pair? default))
        (car default)
        val)))

(define (hash-set! tbl key val)
  (hash-table-set! tbl key val))

(define (hash-remove! tbl key)
  (hash-table-set! tbl key #f))

(define hashq-ref hash-ref)
(define hashq-set! hash-set!)
(define hashv-ref hash-ref)
(define hashv-set! hash-set!)

;; Safe wrapper for calling a procedure and catching s7 errors
(define (%aisleriot-format-error type info)
  (if (and (pair? info) (string? (car info)))
      (catch #t
        (lambda () (apply format #f info))
        (lambda (t i) (format #f "~a: ~a" type info)))
      (format #f "~a: ~a" type info)))

(define (%aisleriot-safe-call proc args)
  (catch #t
    (lambda ()
      (cons #t (apply proc args)))
    (lambda (type info)
      (cons #f (%aisleriot-format-error type info)))))

;; Evaluate all top-level forms from a string in rootlet
(define (%aisleriot-safe-eval str)
  (catch #t
    (lambda ()
      (let ((port (open-input-string str))
            (last-val #t))
        (let loop ((form (read port)))
          (if (eof-object? form)
              (begin
                (close-input-port port)
                (cons #t last-val))
              (begin
                (set! last-val (eval form (rootlet)))
                (loop (read port)))))))
    (lambda (type info)
      (cons #f (%aisleriot-format-error type info)))))
